//! The Alt+Tab overlay: every app of the topbar in the same order, the chosen
//! one large and in colour, the others small and dark.

use crate::*;

const MAIN_W: i32 = 208;
const CELL_W: i32 = 92;
const CELL_MIN: i32 = 44;
const PANEL_H: i32 = 188;
const MAIN_ICON: i32 = 96;
const CELL_ICON: i32 = 48;
const MIN_VISIBLE: Duration = Duration::from_millis(600);

/// The overlay is centred: its width, the width of a small cell, and the first
/// app and number of apps shown. The cells shrink until all apps fit; when even
/// that is not enough, the ones around the chosen app are shown.
#[derive(Debug, PartialEq)]
struct Layout { width: i32, main: i32, cell: i32, first: usize, shown: usize }

fn switcher_layout(screen: i32, windows: usize, chosen: usize) -> Layout {
    let main = MAIN_W.min(screen - 8);
    let others = windows.saturating_sub(1) as i32;
    let room = (screen - 8 - main).max(0);
    let cell = if others == 0 { CELL_W } else { (room / others).clamp(CELL_MIN, CELL_W) };
    let beside = others.min(room / cell);
    let shown = beside as usize + 1;
    let first = chosen.saturating_sub(shown / 2).min(windows.saturating_sub(shown));
    Layout { width: main + beside * cell, main, cell, first, shown }
}

fn app_name(class: &str, title: &str) -> String {
    let name = class.split('\0').filter(|part| !part.is_empty()).next_back().unwrap_or(title);
    let name = name.rsplit('.').next().unwrap_or(name);
    name.split(['-', '_', ' '])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map(|first| first.to_uppercase().chain(chars).collect::<String>()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl Aurora {
    fn switcher_name(&self, window: Window) -> String {
        if self.is_files_client(window) {
            return "Aurora Files".to_string();
        }
        app_name(&self.window_class(window), &self.window_title(window))
    }

    pub(crate) fn show_app_switcher(&mut self) -> AnyResult<()> {
        let w = switcher_layout(i32::from(self.screen_width), self.alt_tab_windows.len(), self.alt_tab_index).width;
        let x = (i32::from(self.screen_width) - w) / 2;
        let y = ((i32::from(self.screen_height) - PANEL_H) / 2).max(0);
        self.conn.configure_window(
            self.ui.app_switcher,
            &ConfigureWindowAux::new()
                .x(x)
                .y(y)
                .width(w as u32)
                .height(PANEL_H as u32)
                .stack_mode(StackMode::ABOVE),
        )?;
        if self.shape_supported {
            let rects = rounded_rect_shape_rects(0, 0, w as u16, PANEL_H as u16, 18);
            for (kind, rects) in [(shape::SK::BOUNDING, rects.as_slice()), (shape::SK::INPUT, &[])] {
                self.conn.shape_rectangles(shape::SO::SET, kind, ClipOrdering::UNSORTED, self.ui.app_switcher, 0, 0, rects)?;
            }
        }
        self.conn.map_window(self.ui.app_switcher)?;
        self.switcher_until = Some(Instant::now() + MIN_VISIBLE);
        self.draw_app_switcher()
    }

    pub(crate) fn draw_app_switcher(&self) -> AnyResult<()> {
        let len = self.alt_tab_windows.len();
        if len == 0 {
            return Ok(());
        }
        let chosen = self.alt_tab_index % len;
        let l = switcher_layout(i32::from(self.screen_width), len, chosen);
        let mut c = Canvas::new(l.width as u16, PANEL_H as u16, Color::rgb(238, 246, 250));
        let label = |c: &mut Canvas, font: &Font<'static>, text: &str, cx: i32, y: i32, size: f32, width: i32, color| {
            c.draw_text_center(font, &crate::settings_list::fit(font, text, size, width), cx, y, size, color);
        };
        let mut x = 0;
        for i in l.first..l.first + l.shown {
            let window = self.alt_tab_windows[i];
            let name = self.switcher_name(window);
            if i == chosen {
                let cx = x + l.main / 2;
                c.draw_round_rect(x + 8, 8, l.main - 16, PANEL_H - 16, 14, Color::rgb(255, 255, 255));
                self.paint_task_icon(&mut c, window, cx - MAIN_ICON / 2, 20, MAIN_ICON, true);
                label(&mut c, &self.bold, &name, cx, 124, 17.0, l.main - 32, INK);
                let title = self.window_title(window);
                label(&mut c, &self.regular, if title == name { "" } else { &title }, cx, 150, 12.0, l.main - 32, MUTED);
                x += l.main;
            } else {
                let icon = CELL_ICON.min(l.cell - 10);
                self.paint_task_icon(&mut c, window, x + (l.cell - icon) / 2, 74 - icon / 2, icon, false);
                if l.cell >= 64 {
                    label(&mut c, &self.regular, &name, x + l.cell / 2, 106, 12.0, l.cell - 8, SOFT_INK);
                }
                x += l.cell;
            }
        }
        self.upload_canvas(self.ui.app_switcher, &c)
    }

    pub(crate) fn hide_app_switcher(&mut self) {
        self.switcher_until = None;
        let _ = self.conn.unmap_window(self.ui.app_switcher);
        let _ = self.conn.flush();
    }

    /// Ends the switch once Alt is up. The overlay stays for a moment even
    /// after a quick tap. Returns whether it was closed.
    pub(crate) fn poll_app_switcher(&mut self, alt_down: bool) -> AnyResult<bool> {
        if alt_down {
            return Ok(false);
        }
        self.alt_tab_index = 0;
        self.alt_tab_windows.clear();
        let done = self.switcher_until.is_some_and(|until| Instant::now() >= until);
        if done {
            self.hide_app_switcher();
        }
        Ok(done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_apps_are_shown_and_the_chosen_one_always() {
        for screen in [320, 480, 540, 1000, 1920, 3840] {
            for windows in 1..40 {
                for chosen in 0..windows {
                    let l = switcher_layout(screen, windows, chosen);
                    assert!(l.width <= screen && l.first + l.shown <= windows);
                    assert!((l.first..l.first + l.shown).contains(&chosen));
                    assert_eq!(l.width, l.main + (l.shown as i32 - 1) * l.cell);
                }
            }
        }
        assert_eq!(switcher_layout(1000, 9, 4).shown, 9);
        assert_eq!(switcher_layout(480, 7, 6).shown, 7);
    }

    #[test]
    fn app_names_come_from_the_class() {
        assert_eq!(app_name("navigator\0firefox\0", "Page"), "Firefox");
        assert_eq!(app_name("org.gnome.text-editor\0org.gnome.text-editor\0", ""), "Text Editor");
        assert_eq!(app_name("", "notes"), "Notes");
    }
}
