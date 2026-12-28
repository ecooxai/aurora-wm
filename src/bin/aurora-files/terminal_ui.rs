//! Terminal tabs, viewport geometry, selection and pointer interaction.
use super::*;
use super::term::{Cell, MAX_PENDING_INPUT};
use super::terminal_clipboard::{ClipboardTask, Completion, prepare_paste};
use std::ops::{Deref, DerefMut, Range};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ScreenId { tab: u64, instance: u64 }

pub(super) struct ShellTab {
    shell: Tab,
    id: u64,
    pub(super) observed_cwd: PathBuf,
    last_title: String,
    pub(super) busy_label: bool,
}

impl ShellTab {
    pub(super) fn new(id: u64, shell: Tab) -> Self {
        // /proc reports the physical cwd even when Files opened a symlink.
        let observed_cwd = std::fs::canonicalize(&shell.cwd).unwrap_or_else(|_| shell.cwd.clone());
        Self { id, observed_cwd, last_title: shell.title.clone(), busy_label: false, shell }
    }

    pub(super) fn owner(&self) -> ScreenId {
        ScreenId { tab: self.id, instance: self.shell.screen_instance() }
    }
}

impl Deref for ShellTab {
    type Target = Tab;
    fn deref(&self) -> &Tab { &self.shell }
}
impl DerefMut for ShellTab {
    fn deref_mut(&mut self) -> &mut Tab { &mut self.shell }
}

#[derive(Debug)]
pub(super) struct TerminalGrid {
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) cols: usize,
    pub(super) rows: usize,
}

impl TerminalGrid {
    pub(super) fn from_rect((x,y,width,height): (i32,i32,i32,i32)) -> Self {
        let available = (height - TAB_BAR_H).max(0);
        let px = ((width - CELL_W) / 2).clamp(0, 10);
        let py = ((available - CELL_H) / 2).clamp(0, 6);
        let bottom = (available - py - CELL_H).clamp(0, 8);
        Self {
            x: x + px,
            y: y + TAB_BAR_H + py,
            cols: ((width - 2 * px).max(0) / CELL_W) as usize,
            rows: ((available - py - bottom).max(0) / CELL_H) as usize,
        }
    }

    fn cell_at(&self, x:i32, y:i32) -> Option<(usize,usize)> {
        if x < self.x || y < self.y { return None; }
        let row = ((y - self.y) / CELL_H) as usize;
        let col = ((x - self.x) / CELL_W) as usize;
        (row < self.rows && col < self.cols).then_some((row,col))
    }
}

type Point = (u64, usize);

/// What a drag extends by: characters, words after a double click, lines
/// after a triple click.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SelectUnit { Cell, Word, Line }

/// The previous press in the terminal, to recognise double and triple clicks.
pub(super) struct LastClick { at: Instant, point: Point, count: u8 }

const MULTI_CLICK: Duration = Duration::from_millis(400);
const AUTOSCROLL_STEP: Duration = Duration::from_millis(50);

fn word_char(cell: &Cell) -> bool {
    !cell.is_padding() && !cell.ch.is_whitespace()
        && !matches!(cell.ch, '"' | '\'' | '`' | '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | '|' | ';' | ',' | '│')
}

/// Bounds of the word or line around `point`, following soft-wrapped rows.
fn unit_bounds(tab: &Tab, unit: SelectUnit, point: Point) -> (Point, Point) {
    if unit == SelectUnit::Cell { return (point, point); }
    let accepts = |(line, col): Point| match unit {
        SelectUnit::Word => tab.line_at(line).and_then(|(cells, _)| cells.get(col)).is_some_and(word_char),
        _ => true,
    };
    if !accepts(point) { return (point, point); }
    let wrap = |line: u64| tab.line_at(line).and_then(|(_, wrap)| wrap);
    let (mut start, mut end) = (point, point);
    loop {
        let previous = if start.1 > 0 { (start.0, start.1 - 1) } else {
            let Some(line) = start.0.checked_sub(1) else { break; };
            match wrap(line) { Some(width) if width > 0 => (line, width - 1), _ => break }
        };
        if !accepts(previous) { break; }
        start = previous;
    }
    loop {
        let wrapped = wrap(end.0);
        let width = wrapped.unwrap_or(tab.cols);
        let next = if end.1 + 1 < width { (end.0, end.1 + 1) }
            else if wrapped.is_some() { (end.0 + 1, 0) } else { break };
        if !accepts(next) { break; }
        end = next;
    }
    (start, end)
}

#[derive(Clone, Copy)]
pub(super) struct TerminalSelection {
    pub(super) owner: ScreenId,
    pub(super) generation: u64,
    start: Point,
    end: Point,
    unit: SelectUnit,
    /// The word or line first clicked, always part of the selection.
    anchor: (Point, Point),
}

impl TerminalSelection {
    fn bounds(&self) -> ((u64,usize), (u64,usize)) {
        (self.start.min(self.end), self.start.max(self.end))
    }

    /// The painter and text collector use exactly the same glyph boundaries.
    pub(super) fn columns(&self, line:u64, cells:&[Cell], wrap:Option<usize>) -> Option<Range<usize>> {
        let (start, end) = self.bounds();
        if !(start.0..=end.0).contains(&line) { return None; }
        let width = wrap.unwrap_or(cells.len()).min(cells.len());
        let mut first = if line == start.0 { start.1.min(width) } else { 0 };
        let mut last = if line == end.0 { end.1.saturating_add(1).min(width) } else { width };
        if first < width && cells[first].continuation { first = first.saturating_sub(1); }
        if last < width && cells[last].continuation { last += 1; }
        if wrap.is_none() {
            while last > first && cells[last-1].is_padding() { last -= 1; }
        }
        Some(first..last)
    }

    fn collect<'a>(&self, line_at: impl Fn(u64) -> Option<(&'a [Cell], Option<usize>)>) -> Result<String,&'static str> {
        let (start,end) = self.bounds();
        let mut text = String::new();
        for line in start.0..=end.0 {
            let (cells, wrap) = line_at(line).ok_or("Selection left scrollback")?;
            let range = self.columns(line, cells, wrap).unwrap();
            for cell in &cells[range] {
                if !cell.continuation {
                    text.extend(cell.chars());
                    if text.len() > MAX_PENDING_INPUT { return Err("Selection exceeds 4 MiB"); }
                }
            }
            if line < end.0 && wrap.is_none() {
                if text.len() == MAX_PENDING_INPUT { return Err("Selection exceeds 4 MiB"); }
                text.push('\n');
            }
        }
        Ok(text)
    }
}

pub(super) struct PendingCopy {
    owner: ScreenId,
    text: Arc<str>,
    due: Option<Instant>,
}

pub(super) struct TerminalClipboard {
    owner: Option<ScreenId>,
    task: ClipboardTask,
    pasting: bool,
    following_input: Vec<u8>,
}

/// A tab nobody is looking at may not ring or take over the clipboard.
fn poll_unseen(tab: &mut Tab) {
    tab.poll();
    tab.take_bell();
    tab.take_clipboard();
}

impl App {
    fn terminal_owner(&self) -> Option<ScreenId> {
        self.tabs.get(self.active_tab).filter(|_| self.terminal_mode != TerminalMode::Hidden).map(ShellTab::owner)
    }

    pub(super) fn clear_terminal_selection(&mut self) {
        self.terminal_selection = None;
        self.terminal_selecting = false;
        self.pending_copy = None;
    }

    pub(super) fn leave_terminal_screen(&mut self) {
        let owner = self.terminal_owner();
        if let Some(job) = self.terminal_clipboard.as_mut() {
            job.task.cancel();
            if job.owner.take().is_some_and(|id| Some(id) == owner) && !job.following_input.is_empty() {
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    let result = tab.write_input(&job.following_input);
                    if let Err(error) = result { self.status = error.to_string(); }
                }
            }
            job.following_input.clear();
        }
        self.clear_terminal_selection();
        self.terminal_mouse_button = None;
        self.last_mouse_cell = None;
        self.terminal_notice = None;
    }

    pub(super) fn validate_terminal_owner(&mut self) {
        let owner = self.terminal_owner();
        let wrong = |id: ScreenId| Some(id) != owner;
        if self.terminal_selection.is_some_and(|s| wrong(s.owner))
            || self.pending_copy.as_ref().is_some_and(|copy| wrong(copy.owner))
            || self.terminal_clipboard.as_ref().and_then(|j| j.owner).is_some_and(wrong)
            || self.terminal_mouse_button.is_some_and(|(id,_,_,_)| wrong(id)) {
            self.leave_terminal_screen();
        } else if self.terminal_selection.is_some_and(|s| {
            self.tabs.get(self.active_tab).is_none_or(|tab| s.generation != tab.screen_generation())
        }) {
            // An in-place scroll region or resize can invalidate row coordinates.
            // A mouse-up snapshot and paste still belong to this live screen.
            self.terminal_selection = None;
            self.terminal_selecting = false;
        }
    }

    fn notice(&mut self, message: impl Into<String>) {
        self.terminal_notice = Some((message.into(), Instant::now()));
    }

    pub(super) fn send_terminal_input(&mut self, bytes:&[u8]) {
        if bytes.is_empty() { return; }
        let Some(owner) = self.terminal_owner() else { return; };
        if let Some(job) = self.terminal_clipboard.as_mut().filter(|j| j.pasting && j.owner == Some(owner)) {
            // Preserve key order while waiting for selection conversion. The
            // clipboard transfer and this short input tail each have a cap.
            if bytes.len() > 64 * 1024 - job.following_input.len() {
                self.notice("Input full while pasting");
            } else { job.following_input.extend_from_slice(bytes); }
        } else if let Err(error) = self.tabs[self.active_tab].write_input(bytes) {
            self.notice(error.to_string());
        }
    }

    fn terminal_cell_at(&self, x:i32, y:i32) -> Option<(usize,usize)> {
        let tab = self.tabs.get(self.active_tab)?;
        self.terminal_grid().cell_at(x,y).filter(|&(r,c)| r < tab.rows && c < tab.cols)
    }

    pub(super) fn update_terminal_selection(&mut self, x:i32, y:i32) -> bool {
        if !self.terminal_selecting { return false; }
        self.terminal_select_pointer = (x, y);
        let grid = self.terminal_grid();
        let Some(tab) = self.tabs.get(self.active_tab) else { return false; };
        // A pointer outside the text selects up to the nearest edge.
        let last_row = grid.rows.min(tab.rows).saturating_sub(1) as i32;
        let last_col = grid.cols.min(tab.cols).saturating_sub(1) as i32;
        let row = (y - grid.y).div_euclid(CELL_H).clamp(0, last_row);
        let col = (x - grid.x).div_euclid(CELL_W).clamp(0, last_col);
        let point = (tab.viewport_line() + row as u64, col as usize);
        let Some(s) = self.terminal_selection.as_mut() else { return false; };
        if s.owner != tab.owner() || s.generation != tab.screen_generation() { return false; }
        let (start, end) = if s.unit == SelectUnit::Cell { (s.start, point) } else {
            let (first, last) = unit_bounds(&tab.shell, s.unit, point);
            (first.min(s.anchor.0), last.max(s.anchor.1))
        };
        if (s.start, s.end) == (start, end) { return false; }
        (s.start, s.end) = (start, end);
        true
    }

    /// While a selection drag is held above or below the text, keep scrolling.
    pub(super) fn autoscroll_terminal_selection(&mut self) -> bool {
        if !self.terminal_selecting || self.terminal_autoscroll_at.elapsed() < AUTOSCROLL_STEP { return false; }
        let (x, y) = self.terminal_select_pointer;
        let grid = self.terminal_grid();
        let below = y - (grid.y + grid.rows as i32 * CELL_H);
        let lines = if y < grid.y { 1 + (grid.y - y) / CELL_H } else if below > 0 { -1 - below / CELL_H } else { return false };
        self.terminal_autoscroll_at = Instant::now();
        let Some(tab) = self.tabs.get_mut(self.active_tab) else { return false; };
        let before = tab.scrollback;
        tab.scroll_view(lines);
        let moved = tab.scrollback != before;
        self.update_terminal_selection(x, y) || moved
    }

    /// Tell the program in the active tab that the window gained or lost focus.
    pub(super) fn terminal_focus_changed(&mut self, focused: bool) {
        self.window_focused = focused;
        if self.focus != Focus::Terminal || self.terminal_owner().is_none() { return; }
        if self.tabs.get(self.active_tab).is_some_and(|tab| tab.focus_events) {
            self.send_terminal_input(if focused { b"\x1b[I" } else { b"\x1b[O" });
        }
    }

    /// Bell and clipboard requests made by the program in the active tab.
    pub(super) fn handle_terminal_requests(&mut self) {
        let Some(tab) = self.tabs.get_mut(self.active_tab) else { return; };
        let (bell, clipboard) = (tab.take_bell(), tab.take_clipboard());
        if bell && self.terminal_bell_at.elapsed() >= Duration::from_millis(250) {
            self.terminal_bell_at = Instant::now();
            let _ = self.conn.bell(0);
        }
        if let Some(text) = clipboard { self.start_terminal_clipboard(ClipboardAction::Copy(text.into())); }
    }

    pub(super) fn finish_terminal_selection(&mut self) {
        if !self.terminal_selecting { return; }
        self.terminal_selecting = false;
        let Some(s) = self.terminal_selection else { return; };
        let Some(tab) = self.tabs.get(self.active_tab).filter(|t| t.owner() == s.owner && t.screen_generation() == s.generation) else { return; };
        match s.collect(|line| tab.line_at(line)) {
            Ok(text) => {
                if s.unit != SelectUnit::Cell || s.start != s.end {
                    // Middle click pastes this in any program.
                    own_primary(&text);
                }
                let due = (text.chars().nth(2).is_some()).then(|| Instant::now() + TERMINAL_COPY_DELAY);
                self.pending_copy = Some(PendingCopy { owner:s.owner, text:text.into(), due });
            }
            Err(message) => self.notice(message),
        }
    }

    pub(super) fn copy_terminal_selection_now(&mut self) {
        if self.terminal_selecting { self.finish_terminal_selection(); }
        let owner = self.terminal_owner();
        let Some(copy) = self.pending_copy.as_mut().filter(|c| Some(c.owner) == owner && !c.text.is_empty()) else { return; };
        copy.due = None;
        let text = Arc::clone(&copy.text);
        self.start_terminal_clipboard(ClipboardAction::Copy(text));
    }

    pub(super) fn start_terminal_clipboard(&mut self, action:ClipboardAction) {
        let Some(owner) = self.terminal_owner() else { return; };
        if self.terminal_clipboard.is_some() {
            self.notice("Clipboard busy");
            return;
        }
        let pasting = matches!(action, ClipboardAction::Paste | ClipboardAction::PastePrimary);
        if pasting {
            self.clear_terminal_selection();
            self.tabs[self.active_tab].scroll_to_bottom();
        }
        match ClipboardTask::start(action) {
            Ok(task) => self.terminal_clipboard = Some(TerminalClipboard {
                owner:Some(owner), task, pasting, following_input:Vec::new(),
            }),
            Err(_) => self.notice("Cannot start clipboard helper"),
        }
    }

    pub(super) fn poll_terminal_clipboard(&mut self) -> bool {
        let mut changed = false;
        if let Some(done) = self.terminal_clipboard.as_ref().and_then(|j| j.task.poll()) {
            let job = self.terminal_clipboard.take().unwrap();
            if job.owner.is_some() && job.owner == self.terminal_owner() {
                match done {
                    Ok(Completion::Copied) => self.notice("Copied to clipboard"),
                    Ok(Completion::Paste(text)) => {
                        let tab = &mut self.tabs[self.active_tab];
                        let text = prepare_paste(text, tab.bracketed_paste);
                        if let Err(error) = tab.write_paste(text.as_bytes()) { self.notice(error.to_string()); }
                    }
                    Err(message) => self.notice(message),
                }
                self.send_terminal_input(&job.following_input);
                changed = true;
            }
        }
        if self.terminal_clipboard.is_none() && self.pending_copy.as_ref().and_then(|c| c.due).is_some_and(|t| Instant::now() >= t) {
            self.copy_terminal_selection_now();
            changed = true;
        }
        changed
    }

    pub(super) fn refresh_terminal_labels(&mut self) -> bool {
        let (first,count,_) = self.terminal_tab_layout();
        let mut changed = false;
        for tab in self.tabs.iter_mut().skip(first).take(count) {
            let busy = tab.busy();
            changed |= busy != tab.busy_label;
            tab.busy_label = busy;
            if tab.last_title != tab.shell.title {
                tab.last_title.clone_from(&tab.shell.title);
                changed = true;
            }
        }
        changed
    }

    pub(super) fn poll_background_terminals(&mut self, cursor:&mut usize, visible:bool) {
        let local = self.tabs.len();
        let total = local + self.terminal_groups.values().map(|g| g.tabs.len()).sum::<usize>();
        if total == 0 { return; }
        let began = Instant::now();
        for _ in 0..total.min(4) {
            let idx = *cursor % total;
            *cursor = idx + 1;
            if idx < local {
                if !visible || idx != self.active_tab { poll_unseen(&mut self.tabs[idx]); }
            } else {
                let mut slot = idx - local;
                for group in self.terminal_groups.values_mut() {
                    if let Some(tab) = group.tabs.get_mut(slot) { poll_unseen(tab); break; }
                    slot -= group.tabs.len();
                }
            }
            if began.elapsed() >= Duration::from_millis(2) { break; }
        }
    }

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

    fn select_terminal_tab(&mut self, idx:usize) {
        if idx < self.tabs.len() && idx != self.active_tab {
            self.leave_terminal_screen();
            self.active_tab = idx;
        }
    }

    pub(super) fn terminal_click(&mut self, x: i32, y: i32, button: u8, state: u16) {
        self.focus = Focus::Terminal;
        let (_, ty, _, _) = self.terminal_rect();
        if y < ty + TAB_BAR_H {
            if matches!(button, 4 | 5) {
                let idx = if button == 4 { self.active_tab.saturating_sub(1) }
                    else { (self.active_tab + 1).min(self.tabs.len().saturating_sub(1)) };
                self.select_terminal_tab(idx);
                return;
            }
            if button != 1 { return; }
            let (first, count, tab_w) = self.terminal_tab_layout();
            let plus_x = 8 + count as i32 * tab_w;
            if x >= i32::from(self.width) - 34 { self.set_terminal_mode(TerminalMode::Hidden); }
            else if (plus_x..plus_x + 27).contains(&x) { self.new_tab(); }
            else if (8..plus_x).contains(&x) {
                let idx = first + ((x - 8) / tab_w) as usize;
                if (x - 8) % tab_w >= tab_w - 24 { self.close_tab(idx); }
                else { self.select_terminal_tab(idx); }
            }
            return;
        }
        if matches!(button, 4 | 5) { return self.terminal_wheel(x, y, button, 3, state); }
        let Some((row,col)) = self.terminal_cell_at(x,y) else { return; };
        let m = Self::modifiers(state);
        let tab = &self.tabs[self.active_tab];
        let owner = tab.owner();
        if tab.mouse_enabled && !m.shift {
            let code = match button { 1..=3 => button - 1, _ => return };
            let bytes = mouse_bytes(code, row, col, true, tab.sgr_mouse, m);
            self.send_terminal_input(&bytes);
            self.terminal_mouse_button = Some((owner, code, row, col));
            self.last_mouse_cell = Some((owner,row,col));
            self.clear_terminal_selection();
        } else if button == 2 {
            self.start_terminal_clipboard(ClipboardAction::PastePrimary);
        } else if button == 1 {
            let point = (tab.viewport_line() + row as u64, col);
            let count = self.terminal_last_click.as_ref()
                .filter(|last| last.at.elapsed() < MULTI_CLICK && last.point == point)
                .map_or(1, |last| last.count % 3 + 1);
            self.terminal_last_click = Some(LastClick { at: Instant::now(), point, count });
            let unit = match count { 1 => SelectUnit::Cell, 2 => SelectUnit::Word, _ => SelectUnit::Line };
            let (start, end) = unit_bounds(&tab.shell, unit, point);
            self.terminal_selection = Some(TerminalSelection {
                owner, generation: tab.screen_generation(), start, end, unit, anchor: (start, end),
            });
            self.terminal_select_pointer = (x, y);
            self.terminal_selecting = true;
            self.pending_copy = None;
            self.terminal_notice = None;
        }
    }

    /// One wheel click: reported to the program, sent as `lines` arrow keys on
    /// the alternate screen, or scrolling `lines` through the history.
    pub(super) fn terminal_wheel(&mut self, x: i32, y: i32, button: u8, lines: i32, state: u16) {
        let Some((row, col)) = self.terminal_cell_at(x, y) else { return; };
        let m = Self::modifiers(state);
        let tab = &mut self.tabs[self.active_tab];
        if tab.mouse_enabled && !m.shift {
            if tab.mouse_tracking == 9 { return; } // X10 mode reports no wheel
            let bytes = mouse_bytes(60 + button, row, col, true, tab.sgr_mouse, m);
            self.send_terminal_input(&bytes);
            self.clear_terminal_selection();
        } else if tab.alternate_screen && tab.alternate_scroll && !m.shift {
            let key = if button == 4 { 0xff52 } else { 0xff54 };
            let bytes = key_bytes(key, Modifiers::default(), tab.application_cursor, tab.application_keypad);
            self.send_terminal_input(&bytes.repeat(lines as usize));
        } else {
            tab.scroll_view(if button == 4 { lines } else { -lines });
        }
    }

    pub(super) fn terminal_release(&mut self, x: i32, y: i32, button: u8, state: u16) {
        if !self.terminal_mouse_button.is_some_and(|(_,code,_,_)| button == code + 1) { return; }
        if let Some((owner,code,last_row,last_col)) = self.terminal_mouse_button.take() {
            let (r,c) = self.terminal_cell_at(x,y).unwrap_or((last_row,last_col));
            if let Some(tab) = self.tabs.get(self.active_tab).filter(|t| t.owner() == owner) {
                if tab.mouse_enabled && tab.mouse_tracking != 9 {
                    let bytes = mouse_bytes(code,r,c,false,tab.sgr_mouse,Self::modifiers(state));
                    self.send_terminal_input(&bytes);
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
        let mut redraw = hover != self.terminal_hover;
        self.terminal_hover = hover;
        let m = Self::modifiers(state);
        if !m.shift && self.terminal_mode != TerminalMode::Hidden {
            if let Some((r,c)) = self.terminal_cell_at(x,y) {
                let tab = &self.tabs[self.active_tab];
                let owner = tab.owner();
                let position = (owner,r,c);
                if self.last_mouse_cell != Some(position) {
                    self.last_mouse_cell = Some(position);
                    let pressed = self.terminal_mouse_button.filter(|p| p.0 == owner).map(|p| p.1);
                    if tab.mouse_tracking == 1003 || (tab.mouse_tracking == 1002 && pressed.is_some()) {
                        let bytes = mouse_bytes(32+pressed.unwrap_or(3), r,c,true,tab.sgr_mouse,m);
                        self.send_terminal_input(&bytes);
                        redraw |= self.terminal_notice.is_some();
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
    fn selection(tab:&Tab, start:(u64,usize), end:(u64,usize)) -> TerminalSelection {
        TerminalSelection {
            owner: ScreenId { tab: 1, instance:tab.screen_instance() },
            generation: tab.screen_generation(), start, end,
            unit: SelectUnit::Cell, anchor: (start, end),
        }
    }

    #[test]
    fn double_click_takes_a_wrapped_word_and_triple_click_the_whole_line() {
        let tab = Tab::from_output(8, 4, b"see /usr/share/x (ok)\r\nnext");
        let word = unit_bounds(&tab, SelectUnit::Word, (0, 5));
        assert_eq!(word, ((0, 4), (1, 7)));
        assert_eq!(unit_bounds(&tab, SelectUnit::Word, (2, 2)), ((2, 2), (2, 3)));
        assert_eq!(unit_bounds(&tab, SelectUnit::Word, (0, 3)), ((0, 3), (0, 3)));
        let line = unit_bounds(&tab, SelectUnit::Line, (1, 1));
        assert_eq!(selection(&tab, line.0, line.1).collect(|l| tab.line_at(l)).unwrap(), "see /usr/share/x (ok)");
    }

    #[test]
    fn copy_only_inserts_newlines_on_hard_breaks_and_keeps_printed_spaces() {
        let tab = Tab::from_output(5, 5, "ABC  D  \r\nXYZ".as_bytes());
        let selected = selection(&tab, (2,2), (0,0));
        assert_eq!(selected.collect(|line| tab.line_at(line)).unwrap(), "ABC  D  \nXYZ");
        let ninety = Tab::from_output(77, 4, &[b'R'; 90]);
        let long = selection(&ninety, (0,0), (1,12));
        assert_eq!(long.collect(|line| ninety.line_at(line)).unwrap(), "R".repeat(90));
    }

    #[test]
    fn both_drag_directions_include_the_complete_wide_glyph_and_skip_wrap_padding() {
        let tab = Tab::from_output(5, 4, "abcd界BCD".as_bytes());
        let tail = selection(&tab, (1,4), (1,1));
        let (cells,wrap) = tab.line_at(1).unwrap();
        assert_eq!(tail.columns(1,cells,wrap), Some(0..5));
        assert_eq!(tail.collect(|line| tab.line_at(line)).unwrap(), "界BCD");
        let through_lead = selection(&tab, (0,0), (1,0));
        assert_eq!(through_lead.columns(1,cells,wrap), Some(0..2));
        assert_eq!(through_lead.collect(|line| tab.line_at(line)).unwrap(), "abcd界");
    }

    #[test]
    fn scrollback_selection_keeps_the_same_absolute_rows_after_scrolling() {
        let mut tab = Tab::from_output(6, 2, b"row1\r\nrow2\r\nrow3\r\nrow4");
        tab.scroll_view(20);
        let first = tab.viewport_line();
        let selected = selection(&tab, (first,0), (first+1,3));
        let snapshot = selected.collect(|line| tab.line_at(line)).unwrap();
        tab.scroll_to_bottom();
        assert!(tab.viewport_line() > first);
        assert_eq!(snapshot, "row1\nrow2");
        assert_eq!(selected.collect(|line| tab.line_at(line)).unwrap(), snapshot);
    }

    #[test]
    fn painted_cells_are_the_pty_size_and_only_complete_cells_accept_hits() {
        for (width, height, expected) in [
            (640, 646, (77, 33)),
            (400, 286, (47, 13)),
            (640, TAB_BAR_H + CELL_H * 2 + 14, (77, 2)),
            (8, TAB_BAR_H + CELL_H, (1, 1)),
            (7, TAB_BAR_H + CELL_H, (0, 1)),
            (8, TAB_BAR_H + CELL_H - 1, (1, 0)),
        ] {
            let grid = TerminalGrid::from_rect((0, 74, width, height));
            assert_eq!((grid.cols, grid.rows), expected);
            let right = grid.x + grid.cols as i32 * CELL_W;
            let bottom = grid.y + grid.rows as i32 * CELL_H;
            assert!(grid.cell_at(right, bottom - 1).is_none());
            assert!(grid.cell_at(right - 1, bottom).is_none());
            if grid.cols > 0 && grid.rows > 0 {
                assert_eq!(grid.cell_at(right-1, bottom-1), Some((grid.rows-1, grid.cols-1)));
                assert!(right <= width && bottom <= 74 + height);
            }
        }
    }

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
