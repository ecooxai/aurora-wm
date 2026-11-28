//! The Files terminal's PTY and incremental VT screen. Each tab owns its shell.
use std::collections::VecDeque;
use std::ffi::CString;
use std::io;
use std::ops::Deref;
use std::os::fd::RawFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::canvas::Color;

pub const TERM_FG: Color = Color::rgb(32, 43, 54);
pub const TERM_BG: Color = Color::rgb(247, 252, 255);
pub const MAX_HISTORY_LINES: usize = 50_000;
// Limit actual cell storage as well as lines on very wide terminals.
const MAX_HISTORY_CELLS: usize = 1_000_000;
const READ_BUDGET: usize = 16 * 1024;
const WRITE_BUDGET: usize = 64 * 1024;

#[derive(Clone)]
pub struct Cell {
    pub ch: char,
    pub fg: Color,
    pub bg: Color,
    pub bold: bool,
    pub underline: bool,
    pub inverse: bool,
    pub continuation: bool,
    wide: bool,
    marks: Option<Box<String>>,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: TERM_FG,
            bg: TERM_BG,
            bold: false,
            underline: false,
            inverse: false,
            continuation: false,
            wide: false,
            marks: None,
        }
    }
}

impl Cell {
    pub fn text(&self) -> String {
        if self.continuation {
            return String::new();
        }
        let mut text = self.ch.to_string();
        if let Some(marks) = &self.marks {
            text.push_str(marks);
        }
        text
    }
}

#[derive(Clone, Default)]
struct Cursor {
    x: usize,
    y: usize,
    wrap: bool,
    origin: bool,
    graphics: [bool; 2],
    charset: usize,
    pen: Cell,
}

pub struct Screen {
    pub cols: usize,
    pub rows: usize,
    pub cur_x: usize,
    pub cur_y: usize,
    pub scrollback: usize,
    grid: Vec<Vec<Cell>>,
    top: usize,
    bottom: usize,
    pen: Cell,
    saved: Cursor,
    wrap: bool,
    origin: bool,
    graphics: [bool; 2],
    charset: usize,
}

impl Screen {
    fn new(cols: usize, rows: usize) -> Self {
        Self {
            cols,
            rows,
            cur_x: 0,
            cur_y: 0,
            scrollback: 0,
            grid: vec![vec![Cell::default(); cols]; rows],
            top: 0,
            bottom: rows - 1,
            pen: Cell::default(),
            saved: Cursor::default(),
            wrap: false,
            origin: false,
            graphics: [false; 2],
            charset: 0,
        }
    }
    fn blank(&self) -> Cell {
        Cell {
            bg: self.pen.bg,
            ..Cell::default()
        }
    }
    fn cursor(&self) -> Cursor {
        Cursor {
            x: self.cur_x,
            y: self.cur_y,
            wrap: self.wrap,
            origin: self.origin,
            graphics: self.graphics,
            charset: self.charset,
            pen: self.pen.clone(),
        }
    }
    fn restore(&mut self, c: Cursor) {
        self.cur_x = c.x.min(self.cols - 1);
        self.cur_y = c.y.min(self.rows - 1);
        self.wrap = c.wrap && self.cur_x == self.cols - 1;
        self.origin = c.origin;
        self.graphics = c.graphics;
        self.charset = c.charset;
        self.pen = c.pen;
    }
    fn home(&mut self) {
        self.cur_x = 0;
        self.cur_y = if self.origin { self.top } else { 0 };
        self.wrap = false;
    }
    fn set_y(&mut self, one_based: usize) {
        let (start, end) = if self.origin {
            (self.top, self.bottom)
        } else {
            (0, self.rows - 1)
        };
        self.cur_y = start.saturating_add(one_based.saturating_sub(1)).min(end);
    }
    fn move_y(&mut self, count: usize, down: bool) {
        if down {
            let end = if self.cur_y <= self.bottom {
                self.bottom
            } else {
                self.rows - 1
            };
            self.cur_y = self.cur_y.saturating_add(count).min(end);
        } else {
            let start = if self.cur_y >= self.top { self.top } else { 0 };
            self.cur_y = self.cur_y.saturating_sub(count).max(start);
        }
    }
    fn clear(&mut self, y: usize, mut start: usize, mut end: usize) {
        let blank = self.blank();
        let row = &mut self.grid[y];
        if start >= end {
            return;
        }
        if start > 0 && row[start].continuation {
            start -= 1;
        }
        if end < row.len() && row[end].continuation {
            end += 1;
        }
        row[start..end].fill(blank);
    }
    fn edit_chars(&mut self, n: usize, insert: bool) {
        let x = self.cur_x;
        let count = n.min(self.cols - x);
        let blank = self.blank();
        let row = &mut self.grid[self.cur_y];
        if insert {
            row[x..].rotate_right(count);
            row[x..x + count].fill(blank.clone());
        } else {
            row[x..].rotate_left(count);
            row[self.cols - count..].fill(blank.clone());
        }
        repair_wide(row, &blank);
    }
}

fn repair_wide(row: &mut [Cell], blank: &Cell) {
    for i in 0..row.len() {
        if (row[i].wide && !row.get(i + 1).is_some_and(|c| c.continuation))
            || (row[i].continuation && (i == 0 || !row[i - 1].wide))
        {
            row[i] = blank.clone();
        }
    }
}

#[derive(Default)]
struct History {
    lines: VecDeque<Vec<Cell>>,
    cells: usize,
}

impl History {
    fn push(&mut self, row: Vec<Cell>) {
        self.cells += row.capacity();
        self.lines.push_back(row);
        while self.lines.len() > MAX_HISTORY_LINES || self.cells > MAX_HISTORY_CELLS {
            self.cells -= self.lines.pop_front().unwrap().capacity();
        }
    }
    fn pop(&mut self) -> Option<Vec<Cell>> {
        let row = self.lines.pop_back()?;
        self.cells -= row.capacity();
        Some(row)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Parse {
    Text,
    Escape,
    Designate(char),
    Csi,
    Osc,
    Ignored,
    StringEscape(bool),
}

pub struct Tab {
    pty: RawFd,
    pub pid: libc::pid_t,
    owns_child: bool,
    screen: Screen,
    other: Option<Screen>,
    history: History,
    pub title: String,
    pub cwd: PathBuf,
    pub dead: bool,
    pub alternate_screen: bool,
    pub bracketed_paste: bool,
    pub application_cursor: bool,
    pub application_keypad: bool,
    pub cursor_visible: bool,
    pub mouse_enabled: bool,
    pub mouse_tracking: u16,
    pub sgr_mouse: bool,
    autowrap: bool,
    insert: bool,
    parse: Parse,
    sequence: String,
    overflow: bool,
    last_printed: Option<char>,
    utf8: [u8; 4],
    utf8_len: usize,
    utf8_need: usize,
    pending: VecDeque<u8>,
}

// The public view fields always refer to the currently displayed screen.
impl Deref for Tab {
    type Target = Screen;
    fn deref(&self) -> &Screen {
        &self.screen
    }
}

fn ansi_color(i: usize, bright: bool) -> Color {
    const NORMAL: [(u8, u8, u8); 8] = [
        (32, 43, 54),
        (190, 58, 66),
        (35, 132, 86),
        (156, 112, 18),
        (45, 105, 185),
        (145, 76, 165),
        (28, 126, 135),
        (190, 196, 202),
    ];
    const BRIGHT: [(u8, u8, u8); 8] = [
        (100, 110, 120),
        (255, 105, 110),
        (90, 210, 141),
        (242, 201, 92),
        (113, 173, 249),
        (217, 147, 234),
        (101, 210, 218),
        (247, 252, 255),
    ];
    let (r, g, b) = if bright { BRIGHT[i] } else { NORMAL[i] };
    Color::rgb(r, g, b)
}

fn color_256(i: usize) -> Color {
    match i {
        0..=15 => ansi_color(i % 8, i >= 8),
        16..=231 => {
            let i = i - 16;
            let level = |v| if v == 0 { 0 } else { (55 + 40 * v) as u8 };
            Color::rgb(level(i / 36), level(i / 6 % 6), level(i % 6))
        }
        _ => {
            let v = (8 + 10 * (i.min(255) - 232)) as u8;
            Color::rgb(v, v, v)
        }
    }
}

// Use the system's Unicode column-width table, with a private thread locale.
// Combining marks attach to the preceding cell. Complex emoji/Indic clusters
// are not fully segmented by wcwidth.
fn char_width(ch: char) -> usize {
    if ch.is_ascii() {
        return 1;
    }
    unsafe extern "C" {
        fn wcwidth(ch: libc::wchar_t) -> libc::c_int;
    }
    struct Locale(libc::locale_t);
    impl Drop for Locale {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { libc::freelocale(self.0) };
            }
        }
    }
    thread_local! {
        static UTF8: Locale = Locale(unsafe {
            libc::newlocale(libc::LC_CTYPE_MASK, c"C.UTF-8".as_ptr(), std::ptr::null_mut())
        });
    }
    let width = UTF8.with(|l| unsafe {
        let previous = if l.0.is_null() {
            std::ptr::null_mut()
        } else {
            libc::uselocale(l.0)
        };
        let width = wcwidth(ch as libc::wchar_t);
        if !previous.is_null() {
            libc::uselocale(previous);
        }
        width
    });
    if width >= 0 {
        return width as usize;
    }
    match ch as u32 {
        0x300..=0x36f
        | 0x1ab0..=0x1aff
        | 0x1dc0..=0x1dff
        | 0x200c..=0x200d
        | 0x20d0..=0x20ff
        | 0xfe00..=0xfe0f
        | 0xfe20..=0xfe2f => 0,
        0x1100..=0x115f
        | 0x2e80..=0xa4cf
        | 0xac00..=0xd7a3
        | 0xf900..=0xfaff
        | 0xff01..=0xff60
        | 0x1f300..=0x1faff
        | 0x20000..=0x3fffd => 2,
        _ => 1,
    }
}

fn winsize(cols: usize, rows: usize) -> libc::winsize {
    libc::winsize {
        ws_col: cols as u16,
        ws_row: rows as u16,
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}

fn setup_master(fd: RawFd) -> bool {
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        flags >= 0
            && libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) == 0
            && libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) == 0
    }
}

fn spawn_pty(cwd: &Path, cols: usize, rows: usize) -> Option<(RawFd, libc::pid_t)> {
    let shell = std::env::var_os("SHELL")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| "/bin/sh".into());
    let shell = CString::new(shell.as_os_str().as_bytes()).ok()?;
    let cwd = CString::new(cwd.as_os_str().as_bytes()).ok()?;
    // Construct argv and envp before fork; the child only calls libc.
    let mut env: Vec<CString> = std::env::vars_os()
        .filter(|(k, _)| k != "TERM" && k != "COLORTERM" && k != "PWD")
        .filter_map(|(k, v)| {
            let mut entry = k.as_bytes().to_vec();
            entry.push(b'=');
            entry.extend_from_slice(v.as_bytes());
            CString::new(entry).ok()
        })
        .collect();
    env.push(c"TERM=xterm-256color".to_owned());
    env.push(c"COLORTERM=truecolor".to_owned());
    let mut envp: Vec<_> = env.iter().map(|e| e.as_ptr()).collect();
    envp.push(std::ptr::null());
    let argv = [shell.as_ptr(), c"-i".as_ptr(), std::ptr::null()];
    let size = winsize(cols, rows);
    let mut master = -1;
    #[cfg(not(target_arch = "wasm32"))]
    let pid = unsafe {
        let pid = libc::forkpty(&mut master, std::ptr::null_mut(), std::ptr::null(), &size);
        if pid == 0 {
            libc::signal(libc::SIGPIPE, libc::SIG_DFL);
            for sig in [
                libc::SIGINT,
                libc::SIGQUIT,
                libc::SIGTSTP,
                libc::SIGTTIN,
                libc::SIGTTOU,
                libc::SIGHUP,
                libc::SIGCHLD,
            ] {
                libc::signal(sig, libc::SIG_DFL);
            }
            let mut mask = std::mem::zeroed();
            libc::sigemptyset(&mut mask);
            libc::sigprocmask(libc::SIG_SETMASK, &mask, std::ptr::null_mut());
            if libc::chdir(cwd.as_ptr()) == 0 {
                libc::execve(shell.as_ptr(), argv.as_ptr(), envp.as_ptr());
            }
            libc::_exit(127);
        }
        pid
    };
    // The wasm32-linux port has spawn but no fork. Opening the slave after
    // SETSID gives the child a controlling terminal, including job control.
    #[cfg(target_arch = "wasm32")]
    let pid = unsafe {
        let mut slave = -1;
        let mut name = [0 as libc::c_char; 128];
        if libc::openpty(
            &mut master,
            &mut slave,
            name.as_mut_ptr(),
            std::ptr::null(),
            &size,
        ) != 0
        {
            return None;
        }
        let mut attr = std::mem::zeroed();
        let mut actions = std::mem::zeroed();
        let mut pid = -1;
        if libc::posix_spawnattr_init(&mut attr) == 0 {
            if libc::posix_spawn_file_actions_init(&mut actions) == 0 {
                let ok = libc::posix_spawnattr_setflags(&mut attr, libc::POSIX_SPAWN_SETSID as _)
                    == 0
                    && libc::posix_spawn_file_actions_addclose(&mut actions, master) == 0
                    && libc::posix_spawn_file_actions_addclose(&mut actions, slave) == 0
                    && libc::posix_spawn_file_actions_addopen(
                        &mut actions,
                        0,
                        name.as_ptr(),
                        libc::O_RDWR,
                        0,
                    ) == 0
                    && libc::posix_spawn_file_actions_adddup2(&mut actions, 0, 1) == 0
                    && libc::posix_spawn_file_actions_adddup2(&mut actions, 0, 2) == 0
                    && libc::posix_spawn_file_actions_addchdir_np(&mut actions, cwd.as_ptr()) == 0;
                if ok {
                    let mut child = 0;
                    if libc::posix_spawn(
                        &mut child,
                        shell.as_ptr(),
                        &actions,
                        &attr,
                        argv.as_ptr() as *const *mut _,
                        envp.as_ptr() as *const *mut _,
                    ) == 0
                    {
                        pid = child;
                    }
                }
                libc::posix_spawn_file_actions_destroy(&mut actions);
            }
            libc::posix_spawnattr_destroy(&mut attr);
        }
        libc::close(slave);
        if pid < 0 {
            libc::close(master);
            return None;
        }
        pid
    };
    if pid < 0 {
        return None;
    }
    if !setup_master(master) {
        unsafe {
            libc::close(master);
        }
        finish_child(pid);
        return None;
    }
    Some((master, pid))
}

// Only wait for the direct child. Its PID cannot be reused until it is
// reaped. Allow an interactive shell to handle HUP before escalating.
fn finish_child(pid: libc::pid_t) {
    if pid <= 0 {
        return;
    }
    if child_finished(pid) {
        return;
    }
    unsafe {
        libc::kill(pid, libc::SIGHUP);
    }
    std::thread::spawn(move || {
        for _ in 0..20 {
            if child_finished(pid) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        unsafe {
            libc::kill(pid, libc::SIGKILL);
        }
        loop {
            if unsafe { libc::waitpid(pid, std::ptr::null_mut(), 0) } >= 0
                || io::Error::last_os_error().kind() != io::ErrorKind::Interrupted
            {
                break;
            }
        }
    });
}

fn child_finished(pid: libc::pid_t) -> bool {
    let rc = unsafe { libc::waitpid(pid, std::ptr::null_mut(), libc::WNOHANG) };
    rc == pid || (rc < 0 && io::Error::last_os_error().raw_os_error() == Some(libc::ECHILD))
}

fn dimensions(cols: usize, rows: usize) -> (usize, usize) {
    let cols = cols.clamp(1, 4096);
    (cols, rows.clamp(1, 1024.min(262144 / cols)))
}

impl Tab {
    pub fn new(cwd: PathBuf, cols: usize, rows: usize) -> Option<Self> {
        let (cols, rows) = dimensions(cols, rows);
        let (pty, pid) = spawn_pty(&cwd, cols, rows)?;
        let mut tab = Self::empty(cwd, cols, rows);
        tab.pty = pty;
        tab.pid = pid;
        tab.owns_child = true;
        Some(tab)
    }

    fn empty(cwd: PathBuf, cols: usize, rows: usize) -> Self {
        let title = cwd
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "shell".into());
        Self {
            pty: -1,
            pid: -1,
            owns_child: false,
            screen: Screen::new(cols, rows),
            other: None,
            history: History::default(),
            title,
            cwd,
            dead: false,
            alternate_screen: false,
            bracketed_paste: false,
            application_cursor: false,
            application_keypad: false,
            cursor_visible: true,
            mouse_enabled: false,
            mouse_tracking: 0,
            sgr_mouse: false,
            autowrap: true,
            insert: false,
            parse: Parse::Text,
            sequence: String::new(),
            overflow: false,
            last_printed: None,
            utf8: [0; 4],
            utf8_len: 0,
            utf8_need: 0,
            pending: VecDeque::new(),
        }
    }

    pub fn busy(&self) -> bool {
        if self.dead || !self.owns_child {
            return false;
        }
        let fg = unsafe { libc::tcgetpgrp(self.pty) };
        fg > 0 && fg != self.pid
    }

    pub fn write_input(&mut self, bytes: &[u8]) {
        if self.dead {
            return;
        }
        self.pending.extend(bytes);
        self.flush_pending();
    }

    fn flush_pending(&mut self) {
        let fd = self.pty;
        if fd < 0 {
            return;
        }
        let mut budget = WRITE_BUDGET;
        while !self.pending.is_empty() && budget > 0 {
            let (bytes, _) = self.pending.as_slices();
            let len = budget.min(bytes.len());
            let n = unsafe { libc::write(fd, bytes.as_ptr().cast(), len) };
            if n > 0 {
                self.pending.drain(..n as usize);
                budget -= n as usize;
            } else if n < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            } else {
                break;
            }
        }
        if self.pending.is_empty() && self.pending.capacity() > WRITE_BUDGET {
            self.pending = VecDeque::new();
        }
    }

    /// Bounded read and write work per UI tick, even if a producer never yields.
    pub fn poll(&mut self) -> bool {
        if self.owns_child && child_finished(self.pid) {
            self.owns_child = false;
        }
        if self.dead || self.pty < 0 {
            return false;
        }
        self.flush_pending();
        let start = Instant::now();
        let mut read = 0;
        let mut buf = [0; 1024];
        while read < READ_BUDGET && (read == 0 || start.elapsed() < Duration::from_millis(2)) {
            let n = unsafe { libc::read(self.pty, buf.as_mut_ptr().cast(), buf.len()) };
            if n > 0 {
                self.feed_bytes(&buf[..n as usize]);
                read += n as usize;
            } else {
                if n < 0 {
                    match io::Error::last_os_error().kind() {
                        io::ErrorKind::Interrupted => continue,
                        io::ErrorKind::WouldBlock => break,
                        _ => {}
                    }
                }
                if self.utf8_len > 0 {
                    self.feed('\u{fffd}');
                    self.utf8_len = 0;
                }
                self.dead = true;
                self.pending = VecDeque::new();
                break;
            }
        }
        self.flush_pending();
        read > 0 || self.dead
    }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        let (cols, rows) = dimensions(cols, rows);
        if (cols, rows) == (self.cols, self.rows) {
            return;
        }
        if self.pty >= 0 {
            unsafe {
                libc::ioctl(self.pty, libc::TIOCSWINSZ, &winsize(cols, rows));
            }
        }
        resize_screen(
            &mut self.screen,
            cols,
            rows,
            (!self.alternate_screen).then_some(&mut self.history),
        );
        if let Some(other) = &mut self.other {
            resize_screen(
                other,
                cols,
                rows,
                self.alternate_screen.then_some(&mut self.history),
            );
        }
    }

    pub fn scroll_view(&mut self, lines: i32) {
        if self.alternate_screen {
            return;
        }
        self.screen.scrollback = self
            .scrollback
            .saturating_add_signed(lines as isize)
            .min(self.history.lines.len());
    }
    pub fn scroll_to_bottom(&mut self) {
        self.screen.scrollback = 0;
    }

    pub fn display_row(&self, row: usize) -> Option<&[Cell]> {
        if row >= self.rows {
            return None;
        }
        let cells = if row < self.scrollback {
            self.history
                .lines
                .get(self.history.lines.len() - self.scrollback + row)?
        } else {
            self.grid.get(row - self.scrollback)?
        };
        Some(&cells[..cells.len().min(self.cols)])
    }

    fn switch_screen(&mut self, mode: usize, enable: bool) {
        if enable == self.alternate_screen {
            return;
        }
        let next = if enable && mode == 1049 {
            let mut alt = Screen::new(self.cols, self.rows);
            alt.pen = self.pen.clone();
            alt
        } else {
            self.other
                .take()
                .unwrap_or_else(|| Screen::new(self.cols, self.rows))
        };
        let old = std::mem::replace(&mut self.screen, next);
        self.other = if !enable && mode == 1047 {
            None
        } else {
            Some(old)
        };
        self.alternate_screen = enable;
    }

    fn scroll(&mut self, top: usize, bottom: usize, n: usize, up: bool, keep: bool) {
        if top > bottom {
            return;
        }
        let n = n.min(bottom + 1 - top);
        if n == 0 {
            return;
        }
        let blank = self.blank();
        let s = &mut self.screen;
        let rows = &mut s.grid[top..=bottom];
        if up {
            rows.rotate_left(n);
            let end = rows.len();
            for row in &mut rows[end - n..] {
                if keep && !self.alternate_screen && top == 0 && bottom + 1 == s.rows {
                    self.history
                        .push(std::mem::replace(row, vec![blank.clone(); s.cols]));
                    if s.scrollback > 0 {
                        s.scrollback = (s.scrollback + 1).min(self.history.lines.len());
                    }
                } else {
                    row.fill(blank.clone());
                }
            }
        } else {
            rows.rotate_right(n);
            for row in &mut rows[..n] {
                row.fill(blank.clone());
            }
        }
    }

    fn index(&mut self, down: bool) {
        self.screen.wrap = false;
        if down && self.cur_y == self.bottom {
            self.scroll(self.top, self.bottom, 1, true, true);
        } else if !down && self.cur_y == self.top {
            self.scroll(self.top, self.bottom, 1, false, false);
        } else if down {
            self.screen.cur_y = (self.cur_y + 1).min(self.rows - 1);
        } else {
            self.screen.cur_y = self.cur_y.saturating_sub(1);
        }
    }

    fn put_char(&mut self, mut ch: char) {
        self.last_printed = Some(ch);
        if self.graphics[self.charset] {
            ch = line_graphic(ch);
        }
        let mut width = char_width(ch);
        if width == 0 {
            let s = &mut self.screen;
            let mut x = if s.wrap {
                s.cur_x
            } else if s.cur_x > 0 {
                s.cur_x - 1
            } else {
                return;
            };
            let row = &mut s.grid[s.cur_y];
            if row[x].continuation {
                x = x.saturating_sub(1);
            }
            let marks = row[x].marks.get_or_insert_with(Default::default);
            // Bound memory even for output containing only combining marks.
            if marks.len() + ch.len_utf8() <= 48 {
                marks.push(ch);
            }
            return;
        }
        if width == 2 && (self.cols == 1 || (!self.autowrap && self.cur_x + 1 == self.cols)) {
            ch = '\u{fffd}';
            width = 1;
        }
        if self.autowrap && (self.wrap || self.cur_x + width > self.cols) {
            self.screen.cur_x = 0;
            self.index(true);
        }
        let s = &mut self.screen;
        if self.insert {
            s.edit_chars(width, true);
        }
        let x = s.cur_x;
        let row = &s.grid[s.cur_y];
        if row[x].continuation || row[x].wide || (width == 2 && row[x + 1].wide) {
            s.clear(s.cur_y, x, x + width);
        }
        let mut cell = s.pen.clone();
        cell.ch = ch;
        cell.wide = width == 2;
        s.grid[s.cur_y][x] = cell;
        if width == 2 {
            let mut tail = s.pen.clone();
            tail.continuation = true;
            s.grid[s.cur_y][x + 1] = tail;
        }
        s.wrap = self.autowrap && x + width == s.cols;
        s.cur_x = (x + width).min(s.cols - 1);
    }

    fn feed_bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            if self.utf8_len != 0 {
                if b & 0xc0 == 0x80 {
                    self.utf8[self.utf8_len] = b;
                    self.utf8_len += 1;
                    if self.utf8_len == self.utf8_need {
                        let ch = std::str::from_utf8(&self.utf8[..self.utf8_len])
                            .ok()
                            .and_then(|s| s.chars().next())
                            .unwrap_or('\u{fffd}');
                        self.utf8_len = 0;
                        self.feed(ch);
                    }
                    continue;
                }
                self.utf8_len = 0;
                self.feed('\u{fffd}');
            }
            match b {
                0..=127 => self.feed(b as char),
                0xc2..=0xf4 => {
                    self.utf8[0] = b;
                    self.utf8_len = 1;
                    self.utf8_need = if b < 0xe0 {
                        2
                    } else if b < 0xf0 {
                        3
                    } else {
                        4
                    };
                }
                _ => self.feed('\u{fffd}'),
            }
        }
    }

    fn begin(&mut self, parse: Parse) {
        self.sequence.clear();
        self.overflow = false;
        self.parse = parse;
    }
    fn append(&mut self, ch: char, cap: usize) {
        if self.sequence.len() + ch.len_utf8() > cap {
            self.overflow = true;
        }
        if !self.overflow {
            self.sequence.push(ch);
        }
    }
    fn finish(&mut self, action: Option<char>) {
        self.parse = Parse::Text;
        if !self.overflow {
            let contents = std::mem::take(&mut self.sequence);
            if let Some(action) = action {
                self.csi(&contents, action);
            } else {
                self.osc(&contents);
            }
            self.sequence = contents;
        }
        self.sequence.clear();
    }

    fn feed(&mut self, ch: char) {
        if matches!(ch, '\x18' | '\x1a') {
            self.begin(Parse::Text);
            return;
        }
        match self.parse {
            Parse::Osc | Parse::Ignored => {
                let osc = self.parse == Parse::Osc;
                if ch == '\x1b' {
                    self.parse = Parse::StringEscape(osc);
                } else if ch == '\u{9c}' || (osc && ch == '\x07') {
                    if osc {
                        self.finish(None);
                    } else {
                        self.parse = Parse::Text;
                    }
                } else if osc && !ch.is_control() {
                    self.append(ch, 4096);
                }
                return;
            }
            Parse::StringEscape(osc) => {
                if ch == '\\' {
                    if osc {
                        self.finish(None);
                    } else {
                        self.parse = Parse::Text;
                    }
                    return;
                }
                self.begin(Parse::Escape);
            }
            _ => {}
        }
        match ch {
            '\x1b' => {
                self.begin(Parse::Escape);
                return;
            }
            '\x08' => {
                self.screen.cur_x = self.cur_x.saturating_sub(1);
                self.screen.wrap = false;
                return;
            }
            '\t' => {
                self.screen.cur_x = ((self.cur_x / 8 + 1) * 8).min(self.cols - 1);
                self.screen.wrap = false;
                return;
            }
            '\n' | '\x0b' | '\x0c' => {
                self.index(true);
                return;
            }
            '\r' => {
                self.screen.cur_x = 0;
                self.screen.wrap = false;
                return;
            }
            '\x0e' | '\x0f' => {
                self.screen.charset = usize::from(ch == '\x0e');
                return;
            }
            ch if ch.is_control() => return,
            _ => {}
        }
        match self.parse {
            Parse::Text => self.put_char(ch),
            Parse::Escape => {
                self.parse = Parse::Text;
                match ch {
                    '[' => self.begin(Parse::Csi),
                    ']' => self.begin(Parse::Osc),
                    'P' | 'X' | '^' | '_' => self.begin(Parse::Ignored),
                    '(' | ')' | '*' | '+' | '%' | '#' => self.parse = Parse::Designate(ch),
                    'D' => self.index(true),
                    'M' => self.index(false),
                    'E' => {
                        self.screen.cur_x = 0;
                        self.index(true);
                    }
                    '7' => self.screen.saved = self.cursor(),
                    '8' => {
                        let c = self.saved.clone();
                        self.screen.restore(c);
                    }
                    '=' | '>' => self.application_keypad = ch == '=',
                    'Z' => self.reply(b"\x1b[?1;2c"),
                    'c' => self.reset(),
                    _ => {}
                }
            }
            Parse::Designate(bank) => {
                if matches!(bank, '(' | ')') {
                    self.screen.graphics[usize::from(bank == ')')] = ch == '0';
                }
                self.parse = Parse::Text;
            }
            Parse::Csi => {
                if ('@'..='~').contains(&ch) {
                    self.finish(Some(ch));
                } else if (' '..='?').contains(&ch) {
                    self.append(ch, 128);
                } else {
                    self.overflow = true;
                }
            }
            _ => {}
        }
    }

    fn reset(&mut self) {
        self.screen = Screen::new(self.cols, self.rows);
        self.other = None;
        self.history = History::default();
        self.alternate_screen = false;
        self.last_printed = None;
        self.application_keypad = false;
        self.application_cursor = false;
        self.bracketed_paste = false;
        self.mouse_enabled = false;
        self.mouse_tracking = 0;
        self.sgr_mouse = false;
        self.cursor_visible = true;
        self.autowrap = true;
        self.insert = false;
    }

    fn reply(&mut self, bytes: &[u8]) {
        // A non-reading application cannot force unlimited query replies into memory.
        if self.pending.len() < WRITE_BUDGET {
            self.pending.extend(bytes);
        }
    }
    fn osc(&mut self, body: &str) {
        let Some((op, value)) = body.split_once(';') else {
            return;
        };
        match op {
            "0" | "2" => self.title = value.chars().take(128).collect(),
            "7" => {
                if let Some(path) = osc_directory(value) {
                    self.cwd = path;
                }
            }
            "10" | "11" if value == "?" => {
                let c = if op == "10" { TERM_FG } else { TERM_BG };
                self.reply(
                    format!(
                        "\x1b]{op};rgb:{:04x}/{:04x}/{:04x}\x1b\\",
                        u16::from(c.r) * 257,
                        u16::from(c.g) * 257,
                        u16::from(c.b) * 257
                    )
                    .as_bytes(),
                );
            }
            _ => {}
        }
    }

    fn csi(&mut self, body: &str, action: char) {
        if action == 'm' && !body.starts_with(['?', '>']) {
            self.sgr(body);
            return;
        }
        let (private, body) = if let Some(rest) = body.strip_prefix('?') {
            ('?', rest)
        } else if let Some(rest) = body.strip_prefix('>') {
            ('>', rest)
        } else {
            (' ', body)
        };
        if !body.bytes().all(|b| b.is_ascii_digit() || b == b';') {
            return;
        }
        let mut params = body.split(';').map(number);
        let p = params.next().unwrap_or(0);
        let q = params.next().unwrap_or(0);
        if matches!(action, 'h' | 'l') {
            for mode in body.split(';').map(number) {
                self.mode(private, mode, action == 'h');
            }
            return;
        }
        match (private, action, p) {
            (' ', 'c', 0) => {
                self.reply(b"\x1b[?1;2c");
                return;
            }
            ('>', 'c', 0) => {
                self.reply(b"\x1b[>0;1;0c");
                return;
            }
            (' ', 'n', 5) => {
                self.reply(b"\x1b[0n");
                return;
            }
            (' ' | '?', 'n', 6) => {
                let y = self
                    .cur_y
                    .saturating_sub(if self.origin { self.top } else { 0 })
                    + 1;
                let prefix = if private == '?' { "?" } else { "" };
                self.reply(format!("\x1b[{prefix}{y};{}R", self.cur_x + 1).as_bytes());
                return;
            }
            (' ', 't', 18) => {
                self.reply(format!("\x1b[8;{};{}t", self.rows, self.cols).as_bytes());
                return;
            }
            _ if private != ' ' => return,
            _ => {}
        }
        let x = self.cur_x;
        let y = self.cur_y;
        let n = p.max(1);
        match action {
            'A' | 'F' | 'B' | 'E' | 'e' => {
                self.screen.move_y(n, matches!(action, 'B' | 'E' | 'e'));
                if matches!(action, 'F' | 'E') {
                    self.screen.cur_x = 0;
                }
            }
            'C' | 'a' => self.screen.cur_x = x.saturating_add(n).min(self.cols - 1),
            'D' => self.screen.cur_x = x.saturating_sub(n),
            'I' => {
                self.screen.cur_x = (x / 8 + n.min(self.cols))
                    .saturating_mul(8)
                    .min(self.cols - 1)
            }
            'Z' => self.screen.cur_x = (x.saturating_sub(1) / 8).saturating_sub(n - 1) * 8,
            'G' | '`' => self.screen.cur_x = n.min(self.cols) - 1,
            'd' => self.screen.set_y(p),
            'H' | 'f' => {
                self.screen.set_y(p);
                self.screen.cur_x = q.max(1).min(self.cols) - 1;
            }
            'K' => self.erase_line(p),
            'J' => {
                let cols = self.cols;
                match p {
                    0 => {
                        self.erase_line(0);
                        for row in y + 1..self.rows {
                            self.screen.clear(row, 0, cols);
                        }
                    }
                    1 => {
                        for row in 0..y {
                            self.screen.clear(row, 0, cols);
                        }
                        self.erase_line(1);
                    }
                    2 => {
                        for row in 0..self.rows {
                            self.screen.clear(row, 0, cols);
                        }
                    }
                    3 if !self.alternate_screen => {
                        self.history = History::default();
                        self.screen.scrollback = 0;
                    }
                    _ => {}
                }
            }
            'L' | 'M' => {
                if (self.top..=self.bottom).contains(&y) {
                    self.scroll(y, self.bottom, n, action == 'M', false);
                }
            }
            'S' | 'T' => self.scroll(self.top, self.bottom, n, action == 'S', true),
            'P' | '@' => self.screen.edit_chars(n, action == '@'),
            'X' => {
                let end = x.saturating_add(n).min(self.cols);
                self.screen.clear(y, x, end);
            }
            'r' => {
                let top = n - 1;
                let bottom = if q == 0 { self.rows } else { q };
                if top < bottom.saturating_sub(1) && bottom <= self.rows {
                    self.screen.top = top;
                    self.screen.bottom = bottom - 1;
                    self.screen.home();
                }
            }
            's' => {
                self.screen.saved = self.cursor();
                return;
            }
            'u' => {
                let c = self.saved.clone();
                self.screen.restore(c);
                return;
            }
            'b' => {
                if let Some(ch) = self.last_printed {
                    for _ in 0..n.min(self.cols) {
                        self.put_char(ch);
                    }
                }
                return;
            }
            _ => return,
        }
        self.screen.wrap = false;
    }

    fn erase_line(&mut self, mode: usize) {
        let (x, y, cols) = (self.cur_x, self.cur_y, self.cols);
        match mode {
            0 => self.screen.clear(y, x, cols),
            1 => self.screen.clear(y, 0, x + 1),
            2 => self.screen.clear(y, 0, cols),
            _ => {}
        }
    }
    fn mode(&mut self, private: char, mode: usize, on: bool) {
        match (private, mode) {
            (' ', 4) => self.insert = on,
            ('?', 1) => self.application_cursor = on,
            ('?', 6) => {
                self.screen.origin = on;
                self.screen.home();
            }
            ('?', 7) => {
                self.autowrap = on;
                self.screen.wrap = false;
            }
            ('?', 25) => self.cursor_visible = on,
            ('?', 47 | 1047 | 1049) => self.switch_screen(mode, on),
            ('?', 1048) => {
                if on {
                    self.screen.saved = self.cursor();
                } else {
                    let c = self.saved.clone();
                    self.screen.restore(c);
                }
            }
            ('?', 9 | 1000 | 1002 | 1003) => {
                if on {
                    self.mouse_tracking = mode as u16;
                } else if self.mouse_tracking == mode as u16 {
                    self.mouse_tracking = 0;
                }
                self.mouse_enabled = self.mouse_tracking != 0;
            }
            ('?', 1006) => self.sgr_mouse = on,
            ('?', 2004) => self.bracketed_paste = on,
            _ => {}
        }
    }

    fn sgr(&mut self, body: &str) {
        let mut groups = body.split(';');
        let pen = &mut self.screen.pen;
        while let Some(group) = groups.next() {
            let mut parts = group.split(':');
            let key = parts.next().unwrap_or("");
            let Ok(code) = (if key.is_empty() {
                Ok(0)
            } else {
                key.parse::<usize>()
            }) else {
                continue;
            };
            match code {
                0 => *pen = Cell::default(),
                1 => pen.bold = true,
                22 => pen.bold = false,
                4 => pen.underline = parts.next() != Some("0"),
                24 => pen.underline = false,
                7 => pen.inverse = true,
                27 => pen.inverse = false,
                30..=37 => pen.fg = ansi_color(code - 30, false),
                39 => pen.fg = TERM_FG,
                40..=47 => pen.bg = ansi_color(code - 40, false),
                49 => pen.bg = TERM_BG,
                90..=97 => pen.fg = ansi_color(code - 90, true),
                100..=107 => pen.bg = ansi_color(code - 100, true),
                38 | 48 | 58 => {
                    let color = if group.contains(':') {
                        let mode = parts.next();
                        // ISO colon form may include a color-space slot.
                        if mode == Some("2") && parts.clone().count() == 4 {
                            parts.next();
                        }
                        extended_color(mode, &mut parts)
                    } else {
                        let mode = groups.next();
                        extended_color(mode, &mut groups)
                    };
                    if let Some(color) = color {
                        if code == 38 {
                            pen.fg = color;
                        } else if code == 48 {
                            pen.bg = color;
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

fn number(s: &str) -> usize {
    // Saturate legal but very long numeric arguments before doing arithmetic.
    s.bytes().fold(0usize, |n, b| {
        n.saturating_mul(10).saturating_add((b - b'0') as usize)
    })
}

fn extended_color<'a>(
    mode: Option<&str>,
    params: &mut impl Iterator<Item = &'a str>,
) -> Option<Color> {
    match mode? {
        "5" => Some(color_256(params.next()?.parse::<u8>().ok()? as usize)),
        "2" => {
            let (r, g, b) = (params.next()?, params.next()?, params.next()?);
            Some(Color::rgb(
                r.parse().ok()?,
                g.parse().ok()?,
                b.parse().ok()?,
            ))
        }
        _ => None,
    }
}

fn resize_screen(s: &mut Screen, cols: usize, rows: usize, mut history: Option<&mut History>) {
    let old_cols = s.cols;
    let removed = (s.cur_y + 1).saturating_sub(rows);
    if removed > 0 {
        for row in s.grid.drain(..removed) {
            if let Some(h) = history.as_mut() {
                h.push(row);
                if s.scrollback > 0 {
                    s.scrollback = (s.scrollback + 1).min(h.lines.len());
                }
            }
        }
        s.cur_y -= removed;
        s.saved.y = s.saved.y.saturating_sub(removed);
    }
    s.grid.truncate(rows);
    if rows > s.rows {
        if let Some(h) = history.as_mut() {
            let count = (rows - s.rows).min(h.lines.len());
            let mut restored: Vec<_> = (0..count).filter_map(|_| h.pop()).collect();
            restored.reverse();
            s.grid.splice(..0, restored);
            s.cur_y += count;
            s.saved.y = s.saved.y.saturating_add(count);
            s.scrollback = s.scrollback.saturating_sub(count);
        }
    }
    let blank = Cell::default();
    for row in &mut s.grid {
        if row.len() != cols {
            row.resize(cols, blank.clone());
            repair_wide(row, &blank);
        }
    }
    s.grid.resize_with(rows, || vec![blank.clone(); cols]);
    s.cur_x = s.cur_x.min(cols - 1);
    s.saved.x = s.saved.x.min(cols - 1);
    s.saved.y = s.saved.y.min(rows - 1);
    s.wrap &= old_cols == cols;
    s.saved.wrap &= old_cols == cols;
    s.cols = cols;
    // Full-screen margins follow the new geometry. Keep custom margins when
    // both ends still exist; full-screen apps can then respond to SIGWINCH.
    if s.top == 0 && s.bottom + 1 == s.rows || s.bottom >= rows {
        s.top = 0;
        s.bottom = rows - 1;
    }
    s.rows = rows;
}

fn osc_directory(value: &str) -> Option<PathBuf> {
    use std::ffi::OsStr;
    let uri = value.strip_prefix("file://")?;
    let path = &uri[uri.find('/')?..];
    let mut decoded = Vec::with_capacity(path.len());
    let mut bytes = path.bytes();
    while let Some(b) = bytes.next() {
        let b = if b == b'%' {
            let hi = char::from(bytes.next()?).to_digit(16)?;
            let lo = char::from(bytes.next()?).to_digit(16)?;
            (hi * 16 + lo) as u8
        } else {
            b
        };
        if b == 0 {
            return None;
        }
        decoded.push(b);
    }
    Some(PathBuf::from(OsStr::from_bytes(&decoded)))
}

fn line_graphic(ch: char) -> char {
    const GRAPHICS: [char; 32] = [
        ' ', '◆', '▒', '␉', '␌', '␍', '␊', '°', '±', '␤', '␋', '┘', '┐', '┌', '└', '┼', '⎺', '⎻',
        '─', '⎼', '⎽', '├', '┤', '┴', '┬', '│', '≤', '≥', 'π', '≠', '£', '·',
    ];
    if ('_'..='~').contains(&ch) {
        GRAPHICS[(ch as usize) - ('_' as usize)]
    } else {
        ch
    }
}

impl Drop for Tab {
    fn drop(&mut self) {
        if self.pty >= 0 {
            if self.owns_child && self.pid > 0 {
                let fg = unsafe { libc::tcgetpgrp(self.pty) };
                // An interactive foreground job normally has its own group.
                // Validate its session before addressing that group.
                if fg > 1 && fg != self.pid && unsafe { libc::getsid(fg) } == self.pid {
                    unsafe {
                        libc::kill(-fg, libc::SIGHUP);
                    }
                }
            }
            unsafe {
                libc::close(self.pty);
            }
        }
        if self.owns_child {
            finish_child(self.pid);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::os::fd::IntoRawFd;
    use std::os::unix::net::UnixStream;

    fn tab(cols: usize, rows: usize) -> Tab {
        Tab::empty(PathBuf::from("/"), cols, rows)
    }
    fn line(tab: &Tab, y: usize) -> String {
        tab.display_row(y)
            .unwrap()
            .iter()
            .map(Cell::text)
            .collect::<String>()
            .trim_end()
            .to_string()
    }

    #[test]
    fn arbitrary_pty_chunks_preserve_utf8_csi_and_osc() {
        let bytes = "é界🚀e\u{301}\x1b[2;3H!\x1b]2;démo界\x1b\\\x1b]7;file://localhost/a%20b\x07X"
            .as_bytes();
        let verify = |t: &Tab| {
            assert_eq!(line(t, 0), "é界🚀e\u{301}");
            assert_eq!(line(t, 1), "  !X");
            assert_eq!(t.title, "démo界");
            assert_eq!(t.cwd, Path::new("/a b"));
            assert!(t.grid[0][2].continuation && t.grid[0][4].continuation);
        };
        for cut in 0..=bytes.len() {
            let mut t = tab(12, 3);
            t.feed_bytes(&bytes[..cut]);
            t.feed_bytes(&bytes[cut..]);
            verify(&t);
        }
        let mut t = tab(12, 3);
        for b in bytes {
            t.feed_bytes(std::slice::from_ref(b));
        }
        verify(&t);
    }

    #[test]
    fn malformed_sequences_and_ignored_strings_resynchronize() {
        let mut t = tab(20, 2);
        t.feed_bytes(b"\xc3A\x1b[31\x18B\x1bPignored\x1b\\\x1b_no title\x1b\\C");
        t.feed_bytes(b"\x1b[");
        t.feed_bytes(&[b'9'; 400]);
        t.feed_bytes(b"mD\x1b]2;");
        t.feed_bytes(&[b'a'; 4200]);
        t.feed_bytes(b"\x1b\\E");
        assert_eq!(line(&t, 0), "�ABCDE");
        assert_eq!(t.title, "shell");
    }

    #[test]
    fn full_screen_program_restores_primary_cursor_pen_view_and_history() {
        let mut t = tab(12, 3);
        t.feed_bytes(b"one\r\ntwo\r\nthree\r\nfour\x1b[31m");
        t.scroll_view(1);
        let before: Vec<_> = (0..3).map(|y| line(&t, y)).collect();
        let cursor = (t.cur_x, t.cur_y);
        t.feed_bytes(b"\x1b[?1049h\x1b[?1049h\x1b[?1;25;1002;1006;2004h\x1b=\x1b[?25l");
        assert!(t.alternate_screen && t.application_cursor && t.application_keypad);
        assert!(t.mouse_enabled && t.sgr_mouse && t.bracketed_paste && !t.cursor_visible);
        assert_eq!(t.mouse_tracking, 1002);
        t.feed_bytes(b"a\r\nb\r\nc\r\nd\r\ne\x1b[32m");
        t.scroll_view(5);
        assert_eq!(t.scrollback, 0);
        assert_eq!(t.history.lines.len(), 1);
        t.feed_bytes(b"\x1b[?25h\x1b>\x1b[?1;1002;1006;2004l\x1b[?1049l\x1b[?1049l");
        assert!(!t.alternate_screen && !t.application_cursor && !t.application_keypad);
        assert!(t.cursor_visible && !t.mouse_enabled && !t.sgr_mouse && !t.bracketed_paste);
        assert_eq!(cursor, (t.cur_x, t.cur_y));
        assert_eq!(before, (0..3).map(|y| line(&t, y)).collect::<Vec<_>>());
        t.scroll_to_bottom();
        t.feed_bytes(b"X");
        assert_eq!(line(&t, 2), "fourX");
        assert!(t.grid[2][4].fg == ansi_color(1, false));
        t.feed_bytes(b"\x1b[?47h");
        assert_eq!(line(&t, 2), "e");
        t.feed_bytes(b"\x1b[?1047l\x1b[?47h");
        assert_eq!(line(&t, 2), "");
    }

    #[test]
    fn margin_scrolling_editing_and_origin_preserve_outside_rows() {
        let mut t = tab(8, 5);
        t.feed_bytes(b"A\r\nB\r\nC\r\nD\r\nE\x1b[2;4r\x1b[?6h\x1b[3;1H\nX");
        assert_eq!(
            (
                line(&t, 0),
                line(&t, 1),
                line(&t, 2),
                line(&t, 3),
                line(&t, 4)
            ),
            ("A".into(), "C".into(), "D".into(), "X".into(), "E".into())
        );
        assert!(t.history.lines.is_empty());
        t.feed_bytes(b"\x1b[1;1H\x1bM\x1b[2;1H\x1b[M");
        assert_eq!(line(&t, 1), "");
        assert_eq!(line(&t, 2), "D");
        t.feed_bytes(b"\x1b[?6l\x1b[5;1H\x1b[L\x1b[M");
        assert_eq!(line(&t, 4), "E");
        t.feed_bytes(b"\x1b[r\x1b[5;1H\n");
        assert_eq!(t.history.lines.len(), 1);
        t.scroll_view(1);
        assert_eq!(line(&t, 0), "A");
        t.feed_bytes(b"\x1b[3J");
        assert_eq!(t.scrollback, 0);
        assert!(t.history.lines.is_empty());
    }

    #[test]
    fn sgr_inverse_color_and_background_erase() {
        let mut t = tab(12, 2);
        t.feed_bytes(b"\x1b[1;4;7;38;5;196;48;2;10;20;30mA\x1b[K");
        let a = &t.grid[0][0];
        assert!(a.bold && a.underline && a.inverse);
        assert!(a.bg == Color::rgb(10, 20, 30) && a.fg == Color::rgb(255, 0, 0));
        assert!(t.grid[0][11].bg == a.bg);
        t.feed_bytes(b"\x1b[22;24;27;38:2::1:2:3;48:5:237mB\x1b[0mC");
        let b = &t.grid[0][1];
        assert!(!b.bold && !b.underline && !b.inverse);
        assert!(b.fg == Color::rgb(1, 2, 3) && b.bg == Color::rgb(58, 58, 58));
        assert!(t.grid[0][2].fg == TERM_FG && t.grid[0][2].bg == TERM_BG);
    }

    #[test]
    fn delayed_wrap_cursor_reports_and_noncursor_sequences() {
        let mut t = tab(4, 4);
        t.feed_bytes(b"abcd\x1b[6n\x1b[1mZ");
        assert_eq!(line(&t, 0), "abcd");
        assert_eq!(line(&t, 1), "Z");
        t.feed_bytes(b"\x1b[2;4r\x1b[?6h\x1b[2;3H\x1b[?6n\x1b[5n\x1b[c\x1b[>c\x1b[18t");
        assert_eq!(
            t.pending.make_contiguous(),
            b"\x1b[1;4R\x1b[?2;3R\x1b[0n\x1b[?1;2c\x1b[>0;1;0c\x1b[8;4;4t"
        );
        t.feed_bytes(b"\x1b7\x1b[1;1H\x1b8!");
        assert_eq!(t.grid[2][2].ch, '!');
    }

    #[test]
    fn wide_overwrite_erase_delete_and_resize_leave_no_orphans() {
        let mut t = tab(6, 3);
        t.feed_bytes("ab界e\u{301}X".as_bytes());
        assert_eq!(t.grid[0][4].text(), "e\u{301}");
        t.feed_bytes(b"\x1b[1;4H!");
        assert_eq!(line(&t, 0), "ab !e\u{301}X");
        t.feed_bytes("\x1b[2;1Habc界\x1b[2;4H\x1b[P".as_bytes());
        assert_eq!(line(&t, 1), "abc");
        t.feed_bytes("\x1b[3;1Hab界\x1b[3;4H\x1b[X".as_bytes());
        assert_eq!(line(&t, 2), "ab");
        t.feed_bytes("\x1b[3;3H界".as_bytes());
        t.resize(3, 3);
        assert_eq!(line(&t, 2), "ab");
        assert!(t.grid.iter().flatten().all(|c| !c.wide && !c.continuation));
        t.feed_bytes("\x1b[3;3H界".as_bytes());
        assert_eq!(line(&t, 2), "界");
        assert!(t.grid[2][1].continuation);
    }

    #[test]
    fn resize_while_alternate_restores_hidden_primary_and_cursor() {
        let mut t = tab(8, 4);
        t.feed_bytes(b"1\r\n2\r\n3\r\n4\x1b[?1049h\x1b[2;1Happ");
        t.resize(6, 2);
        assert_eq!(line(&t, 1), "app");
        assert_eq!(t.history.lines.len(), 2);
        t.feed_bytes(b"\x1b[?1049l");
        assert_eq!((line(&t, 0), line(&t, 1)), ("3".into(), "4".into()));
        assert_eq!((t.cur_x, t.cur_y), (1, 1));
        t.resize(8, 4);
        assert_eq!((line(&t, 0), line(&t, 3)), ("1".into(), "4".into()));
        assert_eq!((t.cur_x, t.cur_y), (1, 3));
        t.feed_bytes(b"\x1b[1;1H");
        t.resize(8, 2);
        assert_eq!(line(&t, 0), "1");
        assert_eq!(t.cur_y, 0);
    }

    #[test]
    fn charset_and_edits_match_common_tui_output() {
        let mut t = tab(10, 3);
        t.feed_bytes(b"\x1b(0lqqk\x1b(B\r\n12345\x1b[2;2H\x1b[2@AB\x1b[2P");
        assert_eq!(line(&t, 0), "┌──┐");
        assert_eq!(line(&t, 1), "1AB45");
        t.feed_bytes(b"\x1b[2;4H\x1b[4h!\x1b[4l\x1b[2;6HX\x1b[2b");
        assert_eq!(line(&t, 1), "1AB!4XXX");
    }

    #[test]
    fn retained_output_is_limited_and_scrolled_view_stays_anchored() {
        let mut t = tab(1, 2);
        t.feed_bytes(b"A\r\nB\r\nC");
        t.scroll_view(1);
        t.feed_bytes(b"\r\nD");
        assert_eq!(line(&t, 0), "A");
        for _ in 0..=MAX_HISTORY_LINES {
            t.scroll(0, 1, 1, true, true);
        }
        assert_eq!(t.history.lines.len(), MAX_HISTORY_LINES);
        assert_eq!(t.scrollback, MAX_HISTORY_LINES);
        t.scroll_view(i32::MIN);
        assert_eq!(t.scrollback, 0);
    }

    fn socket_tab() -> (Tab, UnixStream) {
        let (master, peer) = UnixStream::pair().unwrap();
        master.set_nonblocking(true).unwrap();
        let mut t = tab(80, 4);
        t.pty = master.into_raw_fd();
        (t, peer)
    }

    #[test]
    fn partial_writes_keep_paste_and_following_keys_in_order() {
        let (mut t, mut reader) = socket_tab();
        let small: libc::c_int = 4096;
        let rc = unsafe {
            libc::setsockopt(
                t.pty,
                libc::SOL_SOCKET,
                libc::SO_SNDBUF,
                (&small as *const libc::c_int).cast(),
                std::mem::size_of_val(&small) as _,
            )
        };
        assert_eq!(rc, 0);
        reader.set_nonblocking(true).unwrap();
        let mut expected: Vec<u8> = (0..200_000).map(|i| (i % 151) as u8).collect();
        t.write_input(&expected);
        assert!(!t.pending.is_empty());
        t.write_input(b"\x1b[201~enter\r");
        expected.extend_from_slice(b"\x1b[201~enter\r");
        let mut result = Vec::new();
        let mut buf = [0; 4096];
        for _ in 0..512 {
            t.poll();
            match reader.read(&mut buf) {
                Ok(n) => result.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => panic!("{e}"),
            }
            if result.len() == expected.len() {
                break;
            }
        }
        assert_eq!(result.len(), expected.len());
        assert!(result == expected);
        assert!(t.pending.is_empty());
    }

    #[test]
    fn busy_producer_is_bounded_and_tail_drains_after_exit() {
        let (mut t, mut writer) = socket_tab();
        let payload = [b'X'; READ_BUDGET * 3];
        writer.write_all(&payload).unwrap();
        writer.write_all(b"\r\nfinal").unwrap();
        drop(writer);
        assert!(t.poll());
        assert!(!t.dead);
        let mut remaining: libc::c_int = 0;
        assert_eq!(
            unsafe { libc::ioctl(t.pty, libc::FIONREAD, &mut remaining) },
            0
        );
        assert!(remaining as usize >= payload.len() - READ_BUDGET);
        for _ in 0..1000 {
            t.poll();
            if t.dead {
                break;
            }
        }
        assert!(t.dead);
        assert_eq!(line(&t, t.cur_y), "final");
    }
}
