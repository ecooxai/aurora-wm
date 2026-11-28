//! Pointer interaction and tab geometry shared by input and painting.
use super::*;

impl App {
    pub(super) fn modifiers(state: u16) -> Modifiers {
        Modifiers {
            shift: state & u16::from(KeyButMask::SHIFT) != 0,
            alt: state & u16::from(KeyButMask::MOD1) != 0,
            ctrl: state & u16::from(KeyButMask::CONTROL) != 0,
        }
    }

    /// Keep the active tab and both the new-tab and hide controls visible.
    pub(super) fn terminal_tab_layout(&self) -> (usize, usize, i32) {
        let available = (i32::from(self.width) - 80).max(1);
        let count = self.tabs.len().min((available / 90).max(1) as usize);
        let width = (available / count.max(1) as i32).min(148);
        let first = self.active_tab.saturating_sub(count.saturating_sub(1));
        (first, count, width)
    }

    pub(super) fn terminal_click(&mut self, x: i32, y: i32, button: u8, state: u16) {
        self.focus = Focus::Terminal;
        let (_, ty, _, _) = self.terminal_rect();
        if y < ty + TAB_BAR_H {
            self.clear_terminal_selection();
            if matches!(button, 4 | 5) {
                if button == 4 { self.active_tab = self.active_tab.saturating_sub(1); }
                else { self.active_tab = (self.active_tab + 1).min(self.tabs.len().saturating_sub(1)); }
                return;
            }
            if button != 1 { return; }
            let (first, count, tab_w) = self.terminal_tab_layout();
            let plus_x = 8 + count as i32 * tab_w;
            if x >= i32::from(self.width) - 34 { self.set_terminal_mode(TerminalMode::Hidden); }
            else if (plus_x..plus_x + 27).contains(&x) { self.new_tab(); }
            else if (8..plus_x).contains(&x) {
                let slot = (x - 8) / tab_w;
                let idx = first + slot as usize;
                if (x - 8) % tab_w >= tab_w - 24 { self.close_tab(idx); }
                else { self.active_tab = idx; }
            }
            return;
        }
        let Some((row,col)) = self.terminal_cell_at(x,y) else { return; };
        let m = Self::modifiers(state);
        let Some(tab) = self.tabs.get_mut(self.active_tab) else { return; };
        if tab.mouse_enabled && !m.shift {
            let code = match button { 1..=3 => button - 1, 4 => 64, 5 => 65, _ => return };
            tab.write_input(&mouse_bytes(code, row, col, true, tab.sgr_mouse, m));
            if button <= 3 { self.terminal_mouse_button = Some((code, row, col)); }
            self.last_mouse_cell = Some((row, col));
            self.clear_terminal_selection();
        } else if matches!(button,4|5) {
            if tab.alternate_screen && !m.shift {
                let key = if button == 4 { 0xff52 } else { 0xff54 };
                let bytes = key_bytes(key, Modifiers::default(), tab.application_cursor, tab.application_keypad);
                tab.write_input(&bytes.repeat(3));
            } else {
                tab.scroll_view(if button == 4 { 3 } else { -3 });
            }
            self.clear_terminal_selection();
        } else if button == 1 {
            self.terminal_selection = Some(TerminalSelection { tab: self.active_tab, start: (row,col), end: (row,col) });
            self.terminal_selecting = true;
            self.terminal_copy_due = None;
            self.terminal_notice = None;
        }
    }

    pub(super) fn terminal_release(&mut self, x: i32, y: i32, state: u16) {
        if let Some((code, last_row, last_col)) = self.terminal_mouse_button.take() {
            let (r,c) = self.terminal_cell_at(x,y).unwrap_or((last_row,last_col));
            if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                if tab.mouse_enabled && tab.mouse_tracking != 9 {
                    tab.write_input(&mouse_bytes(code,r,c,false,tab.sgr_mouse,Self::modifiers(state)));
                }
            }
        }
    }

    pub(super) fn terminal_motion(&mut self, x: i32, y: i32, state: u16) -> bool {
        if let Some(offset) = self.divider_drag {
            self.terminal_h = self.terminal_mode.height(i32::from(self.height), i32::from(self.height) - y + offset);
            self.resize_terminals();
            return true;
        }
        let hover = (56..=86).contains(&x) && (18..=48).contains(&y);
        let redraw = hover != self.terminal_hover;
        self.terminal_hover = hover;
        let m = Self::modifiers(state);
        if !m.shift && self.terminal_mode != TerminalMode::Hidden {
            if let Some(cell @ (r,c)) = self.terminal_cell_at(x,y) {
                if self.last_mouse_cell != Some(cell) {
                    self.last_mouse_cell = Some(cell);
                    let pressed = self.terminal_mouse_button.map(|p| p.0);
                    if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                        if tab.mouse_tracking == 1003 || (tab.mouse_tracking == 1002 && pressed.is_some()) {
                            tab.write_input(&mouse_bytes(32+pressed.unwrap_or(3), r,c,true,tab.sgr_mouse,m));
                        }
                    }
                }
            } else { self.last_mouse_cell = None; }
        }
        redraw
    }
}

pub(super) fn term_cjk(ch: char) -> bool {
    matches!(ch as u32, 0x2e80..=0xa4cf | 0xac00..=0xd7af | 0xf900..=0xfaff | 0xff01..=0xff60 | 0x20000..=0x323af)
}

pub(super) fn system_cjk_font() -> Option<Font<'static>> {
    // Most desktop Linux installations already configure a CJK font. Only
    // resolve and load it on a missing glyph, then reuse it for this window.
    let result = Command::new("fc-match")
        .args(["-f", "%{file}\n%{index}", "monospace:charset=754c"]).output().ok()?;
    if !result.status.success() { return None; }
    let output = String::from_utf8(result.stdout).ok()?;
    let (path, index) = output.trim().rsplit_once('\n')?;
    let font = Font::try_from_vec_and_index(std::fs::read(path).ok()?, index.parse().ok()?)?;
    (font.glyph('界').id().0 != 0).then_some(font)
}

#[cfg(test)]
mod layout_tests {
    use super::*;
    #[test]
    fn mode_order_and_bounds_preserve_toolbar_and_one_file_row() {
        let expanded = TerminalMode::Hidden.next();
        let split = expanded.next();
        assert_eq!(split.next(), TerminalMode::Hidden);
        assert_eq!(expanded.height(600, 200), 600 - HEADER_H);
        assert_eq!(split.height(600, 202), 202);
        assert_eq!(split.height(600, 1000), 600 - HEADER_H - DIVIDER_H - ROW_H);
        assert_eq!(split.height(12, 200), 0);
    }
}
