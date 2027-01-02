//! Floating on-screen touch keyboard.
//!
//! An override-redirect window that never takes the input focus: key presses
//! are synthesized with XTEST, so they reach whichever window has the focus
//! (client applications and Aurora's own Files/terminal alike). The topbar
//! keyboard icon, `aurora-wm --toggle-keyboard` and the hide key toggle it;
//! the grip bar along its top edge drags it anywhere, also partly off the screen.
//!
//! Touches are read as XInput2 touch events, one state per finger: the mouse
//! that X emulates follows only the first finger, so while one finger still
//! rested on a key the next key was lost. A real mouse uses the core events.
//!
//! Two layouts: the full one, and a compact one with ten larger keys a row and
//! the symbols on a second page, the default on screens narrower than 600.

use std::time::{Duration, Instant};

use rusttype::Font;
use x11rb::CURRENT_TIME;
use x11rb::connection::Connection;
use x11rb::protocol::shape::{self, ConnectionExt as ShapeConnectionExt};
use x11rb::protocol::xproto::ConnectionExt as XprotoConnectionExt;
use x11rb::protocol::xinput::{self, ConnectionExt as XinputConnectionExt, TouchBeginEvent};
use x11rb::protocol::xproto::*;
use x11rb::protocol::xtest::ConnectionExt as XtestConnectionExt;
use x11rb::wrapper::ConnectionExt as WrapperConnectionExt;

use crate::canvas::*;
use crate::draw_helpers::rounded_rect_shape_rects;
use crate::model::Aurora;
use crate::{AnyResult, DOCK_BOTTOM_MARGIN, DOCK_HEIGHT, TOPBAR_HEIGHT};

const COLS_Q: i32 = 60; // every row is 15 key units wide, in quarter units
const COMPACT_COLS_Q: i32 = 40; // 10 key units
const COMPACT_BELOW: i32 = 600;
const PAD: i32 = 8;
const GAP: i32 = 5;
const GRIP_H: i32 = 34;
/// Width of the grip that always stays on screen.
const GRIP_KEPT: i32 = 64;
/// Width of a button in the strip.
const BUTTON_W: i32 = 46;
const RADIUS: i32 = 14;
const REPEAT_DELAY: Duration = Duration::from_millis(420);
const REPEAT_RATE: Duration = Duration::from_millis(65);
const DOUBLE_TAP: Duration = Duration::from_millis(350);
/// How long a tapped key stays dark.
const POP: Duration = Duration::from_millis(300);
/// Size of the text in the strip.
const TYPED_SIZE: f32 = 24.0;
/// The finger id of the mouse.
const MOUSE: u64 = 0;

const PANEL: Color = Color::rgb(236, 241, 245);
const KEY: Color = Color::rgb(255, 255, 255);
const KEY_FN: Color = Color::rgb(214, 223, 230);
const KEY_LATCHED: Color = Color::rgb(116, 213, 198);
const KEY_SHADOW: Color = Color::rgba(32, 43, 54, 40);
const KEY_TEXT: Color = Color::rgb(32, 43, 54);
const KEY_HINT: Color = Color::rgb(120, 134, 148);

const XK_BACKSPACE: u32 = 0xff08;
const XK_TAB: u32 = 0xff09;
const XK_RETURN: u32 = 0xff0d;
const XK_ESCAPE: u32 = 0xff1b;
const XK_LEFT: u32 = 0xff51;
const XK_UP: u32 = 0xff52;
const XK_RIGHT: u32 = 0xff53;
const XK_DOWN: u32 = 0xff54;
const XK_SHIFT_L: u32 = 0xffe1;
const XK_CONTROL_L: u32 = 0xffe3;
const XK_ALT_L: u32 = 0xffe9;
const XK_SUPER_L: u32 = 0xffeb;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Act {
    /// A printable key: (normal, shifted).
    Char(char, char),
    /// A named non-printing key.
    Key(u32),
    Shift,
    Ctrl,
    Alt,
    Super,
    Hide,
    /// Letters or symbols, in the compact layout.
    Page,
    /// Buttons beside the grip: compact (true) or full layout.
    Layout(bool),
}

/// (action, width in quarter key units)
type Row = &'static [(Act, i32)];

const fn c(a: char, b: char) -> (Act, i32) {
    (Act::Char(a, b), 4)
}

const FULL: [Row; 5] = [
    &[
        c('`', '~'), c('1', '!'), c('2', '@'), c('3', '#'), c('4', '$'), c('5', '%'),
        c('6', '^'), c('7', '&'), c('8', '*'), c('9', '('), c('0', ')'), c('-', '_'),
        c('=', '+'), (Act::Key(XK_BACKSPACE), 8),
    ],
    &[
        (Act::Key(XK_TAB), 6), c('q', 'Q'), c('w', 'W'), c('e', 'E'), c('r', 'R'),
        c('t', 'T'), c('y', 'Y'), c('u', 'U'), c('i', 'I'), c('o', 'O'), c('p', 'P'),
        c('[', '{'), c(']', '}'), (Act::Char('\\', '|'), 6),
    ],
    &[
        (Act::Key(XK_ESCAPE), 7), c('a', 'A'), c('s', 'S'), c('d', 'D'), c('f', 'F'),
        c('g', 'G'), c('h', 'H'), c('j', 'J'), c('k', 'K'), c('l', 'L'), c(';', ':'),
        c('\'', '"'), (Act::Key(XK_RETURN), 9),
    ],
    &[
        (Act::Shift, 9), c('z', 'Z'), c('x', 'X'), c('c', 'C'), c('v', 'V'), c('b', 'B'),
        c('n', 'N'), c('m', 'M'), c(',', '<'), c('.', '>'), c('/', '?'),
        (Act::Key(XK_UP), 4), (Act::Shift, 7),
    ],
    &[
        (Act::Ctrl, 7), (Act::Alt, 6), (Act::Super, 6), (Act::Char(' ', ' '), 26),
        (Act::Key(XK_LEFT), 5), (Act::Key(XK_DOWN), 5), (Act::Key(XK_RIGHT), 5),
    ],
];

const COMPACT_TOOLS: Row = &[
    (Act::Key(XK_ESCAPE), 5), (Act::Key(XK_TAB), 5), (Act::Ctrl, 5), (Act::Alt, 5),
    (Act::Key(XK_LEFT), 5), (Act::Key(XK_DOWN), 5), (Act::Key(XK_UP), 5), (Act::Key(XK_RIGHT), 5),
];

const COMPACT_LETTERS: [Row; 5] = [
    COMPACT_TOOLS,
    &[
        c('q', 'Q'), c('w', 'W'), c('e', 'E'), c('r', 'R'), c('t', 'T'), c('y', 'Y'),
        c('u', 'U'), c('i', 'I'), c('o', 'O'), c('p', 'P'),
    ],
    &[
        GAP_KEY, c('a', 'A'), c('s', 'S'), c('d', 'D'), c('f', 'F'), c('g', 'G'),
        c('h', 'H'), c('j', 'J'), c('k', 'K'), c('l', 'L'), GAP_KEY,
    ],
    &[
        (Act::Shift, 6), c('z', 'Z'), c('x', 'X'), c('c', 'C'), c('v', 'V'), c('b', 'B'),
        c('n', 'N'), c('m', 'M'), (Act::Key(XK_BACKSPACE), 6),
    ],
    &[
        (Act::Page, 7), c(',', '<'), (Act::Char(' ', ' '), 17), c('.', '>'),
        (Act::Key(XK_RETURN), 8),
    ],
];

const COMPACT_SYMBOLS: [Row; 5] = [
    COMPACT_TOOLS,
    &[
        c('1', '1'), c('2', '2'), c('3', '3'), c('4', '4'), c('5', '5'), c('6', '6'),
        c('7', '7'), c('8', '8'), c('9', '9'), c('0', '0'),
    ],
    &[
        c('!', '!'), c('@', '@'), c('#', '#'), c('$', '$'), c('%', '%'), c('^', '^'),
        c('&', '&'), c('*', '*'), c('(', '('), c(')', ')'),
    ],
    &[
        (Act::Shift, 6), c('-', '_'), c('=', '+'), c('/', '?'), c(';', ':'), c('\'', '"'),
        c('[', '{'), c(']', '}'), (Act::Key(XK_BACKSPACE), 6),
    ],
    &[
        (Act::Page, 7), (Act::Super, 5), c('`', '~'), (Act::Char(' ', ' '), 8), c('\\', '|'),
        c('.', '>'), (Act::Key(XK_RETURN), 8),
    ],
];

/// Half a key of empty space.
const GAP_KEY: (Act, i32) = (Act::Char('\0', '\0'), 2);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Full,
    Letters,
    Symbols,
}

impl Kind {
    fn rows(self) -> (&'static [Row; 5], i32) {
        match self {
            Kind::Full => (&FULL, COLS_Q),
            Kind::Letters => (&COMPACT_LETTERS, COMPACT_COLS_Q),
            Kind::Symbols => (&COMPACT_SYMBOLS, COMPACT_COLS_Q),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Latch {
    #[default]
    Off,
    Once,
    Locked,
}

#[derive(Clone, Copy)]
struct KeyRect {
    act: Act,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

#[derive(Default)]
pub(crate) struct TouchKeyboard {
    window: Option<Window>,
    pub(crate) visible: bool,
    pos: Option<(i16, i16)>,
    size: (u16, u16),
    shift: Latch,
    ctrl: bool,
    alt: bool,
    sup: bool,
    last_shift_tap: Option<Instant>,
    /// The layout picked by hand on a wide and on a narrow screen.
    picked: [Option<bool>; 2],
    symbols: bool,
    /// Fingers (or the mouse) and the keys they hold.
    pressed: Vec<(u64, usize)>,
    /// What was typed since the last space, shown at the left of the strip.
    typed: String,
    /// Dark keys and when they get their colour back.
    pops: Vec<(usize, Instant)>,
    /// Finger, its start and the window's position then.
    drag: Option<(u64, i32, i32, i32, i32)>,
    repeat: Option<(u64, Instant)>,
    /// Time of the latest touch, to drop the core events some servers send alongside.
    last_touch: Option<u32>,
    /// Cached keyboard mapping: (min keycode, keysyms per keycode, keysyms).
    keymap: Option<(u8, usize, Vec<u32>)>,
}

impl TouchKeyboard {
    pub(crate) fn window_id(&self) -> Option<Window> {
        self.window
    }

    pub(crate) fn is_window(&self, window: Window) -> bool {
        self.visible && self.window == Some(window)
    }

    /// When the keyboard next has to repeat a key or give one its colour back.
    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.pops
            .iter()
            .filter(|(idx, _)| !self.held(*idx))
            .map(|&(_, until)| until)
            .chain(self.repeat.map(|(_, at)| at))
            .min()
    }

    fn held(&self, idx: usize) -> bool {
        self.pressed.iter().any(|&(_, held)| held == idx)
    }

    fn let_go(&mut self) {
        self.pressed.clear();
        self.pops.clear();
        self.drag = None;
        self.repeat = None;
    }
}

fn layout(w: i32, h: i32, kind: Kind) -> Vec<KeyRect> {
    let inner_w = w - 2 * PAD;
    let (rows, cols) = kind.rows();
    let top = PAD + GRIP_H;
    let row_h = (h - top - PAD + GAP) / rows.len() as i32;
    let mut keys = Vec::with_capacity(70);
    for (r, row) in rows.iter().enumerate() {
        let y = top + r as i32 * row_h;
        let mut q = 0;
        for &(act, wq) in row.iter() {
            let x0 = PAD + q * inner_w / cols;
            let x1 = PAD + (q + wq) * inner_w / cols;
            if act != GAP_KEY.0 {
                keys.push(KeyRect { act, x: x0, y, w: x1 - x0 - GAP, h: row_h - GAP });
            }
            q += wq;
        }
    }
    // Buttons at the right of the grip.
    let buttons = [Act::Layout(true), Act::Layout(false), Act::Hide];
    let (bw, n) = (BUTTON_W, buttons.len() as i32);
    for (i, act) in buttons.into_iter().enumerate() {
        keys.push(KeyRect { act, x: w - PAD - (n - i as i32) * (bw + GAP) + GAP, y: 6, w: bw, h: 30 });
    }
    keys
}

/// The key under a finger. Gaps belong to the nearest key, so a fat finger
/// never lands on nothing; None is the grip.
fn key_at(keys: &[KeyRect], x: i32, y: i32) -> Option<usize> {
    let grip = PAD + GRIP_H - GAP;
    keys.iter()
        .enumerate()
        .filter(|(_, k)| {
            if y < grip {
                k.y < grip && x >= k.x - GAP && x < k.x + k.w + GAP
            } else {
                k.y > grip && y >= k.y - GAP && y < k.y + k.h + GAP
            }
        })
        .min_by_key(|(_, k)| {
            let dx = (x - (k.x + k.w / 2)).abs() - k.w / 2;
            let dy = (y - (k.y + k.h / 2)).abs() - k.h / 2;
            dx.max(0) + dy.max(0)
        })
        .map(|(idx, _)| idx)
}

/// The colour of a key while it is touched.
fn darker(color: Color) -> Color {
    let dim = |v: u8| (u16::from(v) * 18 / 25) as u8;
    Color::rgb(dim(color.r), dim(color.g), dim(color.b))
}

/// What the strip shows after a key: a space or any key that is no character begins anew.
fn note_typed(typed: &mut String, act: Act, shifted: bool, combined: bool) {
    match act {
        _ if combined => {}
        Act::Char(' ', _) => typed.clear(),
        Act::Char(a, b) => typed.push(if shifted { b } else { a }),
        Act::Key(XK_BACKSPACE) => {
            typed.pop();
        }
        _ => typed.clear(),
    }
}

/// The keyboard may hang over the left, right and bottom edges, as long as
/// enough of its grip stays on screen to drag it back.
fn within_reach((x, y): (i32, i32), w: i32, (sw, sh): (i32, i32)) -> (i16, i16) {
    // On the left the buttons are what remains, so some grip beside them too.
    let left = GRIP_KEPT + 3 * (BUTTON_W + GAP) + PAD - w;
    let top = i32::from(TOPBAR_HEIGHT);
    (
        x.clamp(left.min(0), (sw - GRIP_KEPT).max(0)) as i16,
        y.clamp(top, (sh - PAD - GRIP_H).max(top)) as i16,
    )
}

/// Room for the typed text, left of the pill in the middle.
fn typed_width(keyboard: i32) -> i32 {
    (keyboard / 2 - 27 - PAD - 20).max(20)
}

fn repeats(act: Act) -> bool {
    matches!(
        act,
        Act::Key(XK_BACKSPACE | XK_LEFT | XK_RIGHT | XK_UP | XK_DOWN) | Act::Char(' ', _)
    )
}

/// At least 540 px wide, or the whole screen when that is narrower.
fn keyboard_width(screen: i32, compact: bool) -> i32 {
    (screen - 16).clamp(540, if compact { 560 } else { 780 }).min(screen)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_hangs_over_edges_but_can_be_dragged_back() {
        let (w, screen) = (540, (540, 1200));
        assert_eq!(within_reach((-100, 700), w, screen), (-100, 700));
        assert_eq!(within_reach((300, 1000), w, screen), (300, 1000));
        let (x, y) = within_reach((-9999, 9999), w, screen);
        // The strip between the left screen edge and the first button is grip.
        let first = layout(w, 300, Kind::Letters).iter().find(|k| k.act == Act::Layout(true)).unwrap().x;
        assert!(i32::from(x) + first >= GRIP_KEPT);
        assert_eq!(i32::from(y), 1200 - PAD - GRIP_H);
        let (x, y) = within_reach((9999, -9999), w, screen);
        assert_eq!((i32::from(x), i32::from(y)), (540 - GRIP_KEPT, i32::from(TOPBAR_HEIGHT)));
    }

    #[test]
    fn keyboard_is_540_wide_or_fills_a_narrower_screen() {
        let widths = [320, 540, 548, 700, 1920].map(|w| keyboard_width(w, false));
        assert_eq!(widths, [320, 540, 540, 684, 780]);
        assert_eq!([320, 540, 1920].map(|w| keyboard_width(w, true)), [320, 540, 560]);
    }

    #[test]
    fn every_row_is_full_and_every_character_is_there() {
        for kind in [Kind::Full, Kind::Letters, Kind::Symbols] {
            let (rows, cols) = kind.rows();
            for row in rows {
                assert_eq!(row.iter().map(|(_, w)| w).sum::<i32>(), cols);
            }
        }
        let has = |kinds: &[Kind], ch: char| {
            kinds.iter().flat_map(|k| k.rows().0.iter()).flat_map(|row| row.iter())
                .any(|&(act, _)| matches!(act, Act::Char(a, b) if a == ch || b == ch))
        };
        for ch in ' '..='~' {
            assert!(has(&[Kind::Full], ch), "full: {ch}");
            assert!(has(&[Kind::Letters, Kind::Symbols], ch), "compact: {ch}");
        }
    }

    #[test]
    fn taps_find_keys_buttons_and_the_grip() {
        for (w, h, kind) in [(540, 330, Kind::Letters), (780, 320, Kind::Full), (320, 260, Kind::Symbols)] {
            let keys = layout(w, h, kind);
            for (idx, k) in keys.iter().enumerate() {
                assert!(k.x >= 0 && k.x + k.w <= w && k.y >= 0 && k.y + k.h <= h);
                assert_eq!(key_at(&keys, k.x + k.w / 2, k.y + k.h / 2), Some(idx));
            }
            assert_eq!(key_at(&keys, 20, 15), None);
        }
    }

    #[test]
    fn the_strip_shows_what_was_typed_since_the_last_space() {
        let mut typed = String::new();
        let mut key = |act, shifted, combined| {
            note_typed(&mut typed, act, shifted, combined);
            typed.clone()
        };
        assert_eq!(key(Act::Char('h', 'H'), true, false), "H");
        assert_eq!(key(Act::Char('i', 'I'), false, false), "Hi");
        assert_eq!(key(Act::Char('c', 'C'), false, true), "Hi"); // Ctrl+C types nothing
        assert_eq!(key(Act::Key(XK_BACKSPACE), false, false), "H");
        assert_eq!(key(Act::Char(' ', ' '), false, false), "");
        key(Act::Char('a', 'A'), false, false);
        assert_eq!(key(Act::Key(XK_RETURN), false, false), "");
    }

    #[test]
    fn a_key_stays_dark_while_a_finger_holds_it() {
        let until = Instant::now();
        let mut osk = TouchKeyboard { pops: vec![(3, until)], pressed: vec![(9, 3)], ..Default::default() };
        assert_eq!(osk.deadline(), None);
        osk.pressed.clear();
        assert_eq!(osk.deadline(), Some(until));
    }
}

impl Aurora {
    fn osk_narrow(&self) -> bool {
        i32::from(self.screen_width) < COMPACT_BELOW
    }

    fn osk_kind(&self) -> Kind {
        let narrow = self.osk_narrow();
        match (self.osk.picked[usize::from(narrow)].unwrap_or(narrow), self.osk.symbols) {
            (false, _) => Kind::Full,
            (true, false) => Kind::Letters,
            (true, true) => Kind::Symbols,
        }
    }

    fn osk_keys(&self) -> Vec<KeyRect> {
        let (w, h) = self.osk.size;
        layout(i32::from(w), i32::from(h), self.osk_kind())
    }

    fn osk_size(&self) -> (u16, u16) {
        let kind = self.osk_kind();
        let (rows, cols) = kind.rows();
        let w = keyboard_width(i32::from(self.screen_width), kind != Kind::Full);
        // Keys about as tall as they are wide, but never huge on wide screens.
        let unit = (w - 2 * PAD) * 4 / cols;
        let row_h = unit.clamp(38, 52) + GAP;
        let h = PAD + GRIP_H + row_h * rows.len() as i32 - GAP + PAD;
        (w as u16, h as u16)
    }

    fn osk_clamped_pos(&self, x: i32, y: i32) -> (i16, i16) {
        within_reach(
            (x, y),
            self.osk.size.0.into(),
            (self.screen_width.into(), self.screen_height.into()),
        )
    }

    pub(crate) fn toggle_touch_keyboard(&mut self) -> AnyResult<()> {
        if self.osk.visible {
            self.hide_touch_keyboard()
        } else {
            self.show_touch_keyboard()
        }
    }

    pub(crate) fn show_touch_keyboard(&mut self) -> AnyResult<()> {
        self.osk.size = self.osk_size();
        let (w, h) = self.osk.size;
        let pos = match self.osk.pos {
            Some((x, y)) => self.osk_clamped_pos(i32::from(x), i32::from(y)),
            None => self.osk_clamped_pos(
                (i32::from(self.screen_width) - i32::from(w)) / 2,
                i32::from(self.screen_height)
                    - i32::from(h)
                    - i32::from(DOCK_HEIGHT + DOCK_BOTTOM_MARGIN)
                    - 10,
            ),
        };
        self.osk.pos = Some(pos);
        let window = match self.osk.window {
            Some(window) => window,
            None => {
                let window = self.conn.generate_id()?;
                let aux = CreateWindowAux::new()
                    .override_redirect(1)
                    .event_mask(
                        EventMask::EXPOSURE
                            | EventMask::BUTTON_PRESS
                            | EventMask::BUTTON_RELEASE
                            | EventMask::BUTTON1_MOTION,
                    )
                    .cursor(self.cursor)
                    .background_pixel(0)
                    .backing_store(BackingStore::WHEN_MAPPED);
                self.conn.create_window(
                    self.depth,
                    window,
                    self.root,
                    pos.0,
                    pos.1,
                    w,
                    h,
                    0,
                    WindowClass::INPUT_OUTPUT,
                    self.visual,
                    &aux,
                )?;
                // Never a focus target, whatever a window manager would think.
                let hints = [1u32, 0, 0, 0, 0, 0, 0, 0, 0];
                self.conn.change_property32(
                    PropMode::REPLACE,
                    window,
                    AtomEnum::WM_HINTS,
                    AtomEnum::WM_HINTS,
                    &hints,
                )?;
                self.conn.change_property8(
                    PropMode::REPLACE,
                    window,
                    AtomEnum::WM_NAME,
                    AtomEnum::STRING,
                    b"Aurora Keyboard",
                )?;
                self.osk_select_touch(window);
                self.osk.window = Some(window);
                window
            }
        };
        self.conn.configure_window(
            window,
            &ConfigureWindowAux::new()
                .x(i32::from(pos.0))
                .y(i32::from(pos.1))
                .width(u32::from(w))
                .height(u32::from(h))
                .stack_mode(StackMode::ABOVE),
        )?;
        let rects = rounded_rect_shape_rects(0, 0, w, h, RADIUS);
        self.conn.shape_rectangles(
            shape::SO::SET,
            shape::SK::BOUNDING,
            ClipOrdering::UNSORTED,
            window,
            0,
            0,
            &rects,
        )?;
        self.osk.keymap = None;
        self.osk.visible = true;
        self.osk.let_go();
        self.conn.map_window(window)?;
        self.conn.sync()?;
        self.redraw_touch_keyboard()?;
        self.redraw_topbar()?;
        self.conn.flush()?;
        Ok(())
    }

    pub(crate) fn hide_touch_keyboard(&mut self) -> AnyResult<()> {
        if !self.osk.visible {
            return Ok(());
        }
        self.osk_release_modifiers()?;
        self.osk.visible = false;
        self.osk.symbols = false;
        self.osk.typed.clear();
        self.osk.let_go();
        if let Some(window) = self.osk.window {
            self.conn.unmap_window(window)?;
        }
        self.redraw_topbar()?;
        self.conn.flush()?;
        Ok(())
    }

    /// The screen turned or changed its size: fit the keyboard to it, at the
    /// usual place, instead of leaving keys beyond the edge.
    pub(crate) fn refit_touch_keyboard(&mut self) -> AnyResult<()> {
        self.osk.pos = None;
        if self.osk.visible { self.show_touch_keyboard() } else { Ok(()) }
    }

    /// Switch the layout; the keyboard keeps its middle and its lower edge.
    fn osk_pick_layout(&mut self, compact: bool) -> AnyResult<()> {
        let narrow = usize::from(self.osk_narrow());
        let (old_w, old_h) = self.osk.size;
        self.osk.picked[narrow] = Some(compact);
        self.osk.symbols = false;
        self.osk.size = self.osk_size();
        let (w, h) = self.osk.size;
        if let Some((x, y)) = self.osk.pos {
            self.osk.pos = Some((
                x + (old_w as i16 - w as i16) / 2,
                y + old_h as i16 - h as i16,
            ));
        }
        self.show_touch_keyboard()
    }

    /// Without XInput 2.2 the core events still work, for one finger.
    fn osk_select_touch(&self, window: Window) {
        let select = || -> AnyResult<()> {
            self.conn.xinput_xi_query_version(2, 2)?.reply()?;
            self.conn.xinput_xi_select_events(
                window,
                &[xinput::EventMask {
                    deviceid: 1, // XIAllMasterDevices
                    mask: vec![
                        xinput::XIEventMask::TOUCH_BEGIN
                            | xinput::XIEventMask::TOUCH_UPDATE
                            | xinput::XIEventMask::TOUCH_END,
                    ],
                }],
            )?
            .check()?;
            Ok(())
        };
        if let Err(err) = select() {
            eprintln!("aurora-wm: touch keyboard: one finger at a time: {err}");
        }
    }

    pub(crate) fn raise_touch_keyboard(&self) -> AnyResult<()> {
        if let (true, Some(window)) = (self.osk.visible, self.osk.window) {
            self.conn
                .configure_window(window, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE))?;
        }
        Ok(())
    }

    /// Whether a root-relative point falls on the visible keyboard.
    pub(crate) fn touch_keyboard_contains(&self, root_x: i16, root_y: i16) -> bool {
        let (Some((x, y)), true) = (self.osk.pos, self.osk.visible) else {
            return false;
        };
        let (w, h) = self.osk.size;
        point_in_rect(
            i32::from(root_x),
            i32::from(root_y),
            i32::from(x),
            i32::from(y),
            i32::from(w),
            i32::from(h),
        )
    }

    // ------------------------------------------------------------- drawing

    fn osk_label(&self, act: Act) -> (String, Option<String>) {
        let shifted = self.osk.shift != Latch::Off;
        match act {
            Act::Char(' ', _) => (String::new(), None),
            Act::Char(a, b) if a.is_ascii_alphabetic() => {
                ((if shifted { b } else { a }).to_string(), None)
            }
            Act::Char(a, b) if a == b => (a.to_string(), None),
            Act::Char(a, b) => {
                if shifted {
                    (b.to_string(), Some(a.to_string()))
                } else {
                    (a.to_string(), Some(b.to_string()))
                }
            }
            Act::Key(XK_TAB) => ("Tab".into(), None),
            Act::Key(XK_ESCAPE) => ("Esc".into(), None),
            Act::Ctrl => ("Ctrl".into(), None),
            Act::Alt => ("Alt".into(), None),
            Act::Super => ("Super".into(), None),
            Act::Page => ((if self.osk.symbols { "abc" } else { "?123" }).into(), None),
            _ => (String::new(), None),
        }
    }

    fn osk_key_color(&self, act: Act, pressed: bool) -> Color {
        let latched = match act {
            Act::Shift => self.osk.shift != Latch::Off,
            Act::Ctrl => self.osk.ctrl,
            Act::Alt => self.osk.alt,
            Act::Super => self.osk.sup,
            _ => false,
        };
        let color = if latched {
            KEY_LATCHED
        } else if matches!(act, Act::Char(..)) {
            KEY
        } else if matches!(act, Act::Hide | Act::Layout(_)) {
            PANEL // only the icon shows
        } else {
            KEY_FN
        };
        if pressed { darker(color) } else { color }
    }

    fn osk_draw_key(&self, cv: &mut Canvas, k: &KeyRect, ox: i32, oy: i32, pressed: bool) {
        let (x, y, w, h) = (k.x - ox, k.y - oy, k.w, k.h);
        let color = self.osk_key_color(k.act, pressed);
        if color != PANEL {
            if !matches!(k.act, Act::Hide | Act::Layout(_)) {
                cv.draw_round_rect(x, y + 1, w, h, 7, KEY_SHADOW);
            }
            cv.draw_round_rect(x, y, w, h, 7, color);
        }
        let cx = x + w / 2;
        let cy = y + h / 2;
        let ink = KEY_TEXT;
        match k.act {
            Act::Key(XK_BACKSPACE) => {
                // An arrow-shaped tag with a cross.
                let l = cx - 13;
                let r = cx + 12;
                cv.draw_line(l, cy, l + 8, cy - 8, 2, ink);
                cv.draw_line(l, cy, l + 8, cy + 8, 2, ink);
                cv.draw_line(l + 8, cy - 8, r, cy - 8, 2, ink);
                cv.draw_line(l + 8, cy + 8, r, cy + 8, 2, ink);
                cv.draw_line(r, cy - 8, r, cy + 8, 2, ink);
                cv.draw_line(cx - 2, cy - 4, cx + 6, cy + 4, 2, ink);
                cv.draw_line(cx - 2, cy + 4, cx + 6, cy - 4, 2, ink);
            }
            Act::Key(XK_RETURN) => {
                cv.draw_line(cx + 10, cy - 8, cx + 10, cy + 3, 2, ink);
                cv.draw_line(cx + 10, cy + 3, cx - 10, cy + 3, 2, ink);
                cv.draw_line(cx - 10, cy + 3, cx - 4, cy - 3, 2, ink);
                cv.draw_line(cx - 10, cy + 3, cx - 4, cy + 9, 2, ink);
            }
            Act::Shift => {
                let filled = self.osk.shift == Latch::Locked;
                cv.draw_line(cx, cy - 10, cx - 9, cy, 2, ink);
                cv.draw_line(cx, cy - 10, cx + 9, cy, 2, ink);
                cv.draw_line(cx - 9, cy, cx - 4, cy, 2, ink);
                cv.draw_line(cx + 9, cy, cx + 4, cy, 2, ink);
                cv.draw_line(cx - 4, cy, cx - 4, cy + 8, 2, ink);
                cv.draw_line(cx + 4, cy, cx + 4, cy + 8, 2, ink);
                cv.draw_line(cx - 4, cy + 8, cx + 4, cy + 8, 2, ink);
                if filled {
                    cv.draw_rect(cx - 4, cy + 11, 9, 2, ink);
                }
            }
            Act::Key(dir @ (XK_LEFT | XK_RIGHT | XK_UP | XK_DOWN)) => {
                let (dx, dy) = match dir {
                    XK_LEFT => (-1, 0),
                    XK_RIGHT => (1, 0),
                    XK_UP => (0, -1),
                    _ => (0, 1),
                };
                let tip = (cx + dx * 7, cy + dy * 7);
                let a = (cx - dx * 4 + dy * 7, cy - dy * 4 + dx * 7);
                let b = (cx - dx * 4 - dy * 7, cy - dy * 4 - dx * 7);
                cv.draw_line(tip.0, tip.1, a.0, a.1, 3, ink);
                cv.draw_line(tip.0, tip.1, b.0, b.1, 3, ink);
            }
            Act::Hide => {
                cv.draw_line(cx - 9, cy - 4, cx, cy + 5, 3, ink);
                cv.draw_line(cx + 9, cy - 4, cx, cy + 5, 3, ink);
            }
            Act::Layout(compact) => {
                // A square keyboard with few keys, or a wide one with many; the one in use is dark.
                let (half, dots) = if compact { (10, 3) } else { (15, 5) };
                let ink = if compact == (self.osk_kind() != Kind::Full) { KEY_TEXT } else { KEY_HINT };
                cv.draw_round_rect(cx - half, cy - 10, half * 2, 20, 4, ink);
                for row in 0..2 {
                    for i in 0..dots {
                        cv.draw_rect(cx - dots * 5 / 2 + i * 5 + 1, cy - 6 + row * 5, 3, 3, color);
                    }
                }
                cv.draw_rect(cx - half + 5, cy + 4, half * 2 - 10, 2, color);
            }
            Act::Char(' ', _) => {
                cv.draw_rect(cx - 30, cy + 6, 60, 2, KEY_HINT);
            }
            act => {
                let (label, hint) = self.osk_label(act);
                let alpha = matches!(act, Act::Char(a, _) if a.is_ascii_alphabetic());
                let word = label.chars().count() > 1;
                let font: &Font<'static> = if word { &self.bold } else { &self.regular };
                let mut size: f32 = if word { 22.5 } else if alpha { 33.0 } else { 30.0 };
                size = size.min(h as f32 * 0.8);
                // Long names in narrow keys shrink to fit.
                let wide = measure_exact(font, &label, size);
                if wide > w - 6 {
                    size *= (w - 6) as f32 / wide as f32;
                }
                let th = (size * 0.72) as i32;
                let ty = cy - th / 2 - (size * 0.28) as i32;
                // Room for the second character in the corner.
                let cx = if hint.is_some() { cx - w / 12 } else { cx };
                cv.draw_text_center(font, &label, cx, ty, size, ink);
                if let Some(hint) = hint {
                    let size = (w as f32 * 0.38).min(18.0);
                    cv.draw_text_right(&self.regular, &hint, x + w - 4, y + 1, size, KEY_HINT);
                }
            }
        }
    }

    /// Paint one part of the keyboard: the strip with what was typed, and keys.
    fn osk_paint(&self, x: i32, y: i32, w: i32, h: i32) -> AnyResult<()> {
        let Some(window) = self.osk.window.filter(|_| self.osk.visible) else { return Ok(()) };
        let kw = i32::from(self.osk.size.0);
        let mut cv = Canvas::new(w as u16, h as u16, PANEL);
        // Letters are already sized to their keys.
        cv.exact_text = true;
        // Grip: a pill in the middle of the top strip.
        cv.draw_round_rect(kw / 2 - 27 - x, PAD + 9 - y, 54, 6, 3, Color::rgb(176, 189, 200));
        let touches = |k: &KeyRect| k.x < x + w && k.x + k.w > x && k.y < y + h && k.y + k.h + 2 > y;
        let keys = self.osk_keys();
        for (idx, k) in keys.iter().enumerate().filter(|(_, k)| touches(k)) {
            let pressed = self.osk.pops.iter().any(|&(dark, _)| dark == idx);
            self.osk_draw_key(&mut cv, k, x, y, pressed);
        }
        if y < PAD + GRIP_H && !self.osk.typed.is_empty() {
            // The end of a long word stays in sight.
            let mut shown: &str = &self.osk.typed;
            while measure_exact(&self.regular, shown, TYPED_SIZE) > typed_width(kw) {
                shown = &shown[shown.chars().next().map_or(0, char::len_utf8)..];
            }
            cv.draw_text(&self.regular, shown, PAD + 6 - x, 7 - y, TYPED_SIZE, KEY_TEXT);
        }
        self.upload_canvas_at(window, &cv, x, y)
    }

    pub(crate) fn redraw_touch_keyboard(&mut self) -> AnyResult<()> {
        let (w, h) = self.osk.size;
        self.osk_paint(0, 0, i32::from(w), i32::from(h))
    }

    fn osk_redraw_key(&self, idx: usize) -> AnyResult<()> {
        let Some(k) = self.osk_keys().get(idx).copied() else { return Ok(()) };
        self.osk_paint(k.x, k.y, k.w, k.h + 1)
    }

    fn osk_redraw_typed(&self) -> AnyResult<()> {
        self.osk_paint(PAD, 4, typed_width(i32::from(self.osk.size.0)) + 10, GRIP_H)
    }

    // ------------------------------------------------------------- input

    /// The mouse, or a finger on a server without touch events.
    pub(crate) fn handle_touch_keyboard_press(&mut self, ev: ButtonPressEvent) -> AnyResult<()> {
        let touched = self.osk.pressed.iter().any(|&(id, _)| id != MOUSE)
            || self.osk.last_touch.is_some_and(|t| ev.time.wrapping_sub(t) <= 35);
        if ev.detail != 1 || touched {
            return Ok(());
        }
        self.osk_down(MOUSE, (ev.event_x.into(), ev.event_y.into()), (ev.root_x.into(), ev.root_y.into()))
    }

    pub(crate) fn handle_touch_keyboard_release(&mut self, _ev: ButtonReleaseEvent) -> AnyResult<()> {
        self.osk_up(MOUSE)
    }

    pub(crate) fn handle_touch_keyboard_motion(&mut self, ev: MotionNotifyEvent) -> AnyResult<()> {
        self.osk_move(MOUSE, (ev.root_x.into(), ev.root_y.into()))
    }

    /// Phase: 0 begins, 1 moves, 2 ends. The coordinates are physical 16.16.
    pub(crate) fn handle_touch_keyboard_touch(&mut self, phase: u8, ev: &TouchBeginEvent) -> AnyResult<()> {
        let lg = |v: i32| crate::scale::lg(v >> 16);
        let id = u64::from(ev.sourceid) << 32 | u64::from(ev.detail);
        let root = (lg(ev.root_x), lg(ev.root_y));
        self.last_pointer_activity = Instant::now();
        self.osk.last_touch = Some(ev.time);
        match phase {
            0 => self.osk_down(id, (lg(ev.event_x), lg(ev.event_y)), root)?,
            1 => self.osk_move(id, root)?,
            _ => self.osk_up(id)?,
        }
        self.conn.flush()?;
        Ok(())
    }

    fn osk_down(&mut self, id: u64, (x, y): (i32, i32), root: (i32, i32)) -> AnyResult<()> {
        let keys = self.osk_keys();
        let Some(idx) = key_at(&keys, x, y) else {
            if y < PAD + GRIP_H && self.osk.drag.is_none() {
                let (wx, wy) = self.osk.pos.unwrap_or((0, 0));
                self.osk.drag = Some((id, root.0, root.1, wx.into(), wy.into()));
            }
            return Ok(());
        };
        let act = keys[idx].act;
        self.osk.pressed.retain(|&(held, _)| held != id);
        self.osk.pressed.push((id, idx));
        self.osk.pops.retain(|&(old, _)| old != idx);
        self.osk.pops.push((idx, Instant::now() + POP));
        self.osk.repeat = repeats(act).then(|| (id, Instant::now() + REPEAT_DELAY));
        self.osk_redraw_key(idx)?;
        self.conn.flush()?;
        match act {
            Act::Shift => {
                let now = Instant::now();
                let double = self.osk.last_shift_tap.is_some_and(|t| now - t < DOUBLE_TAP);
                self.osk.shift = match (self.osk.shift, double) {
                    (Latch::Off, _) => Latch::Once,
                    (Latch::Once, true) => Latch::Locked,
                    _ => Latch::Off,
                };
                self.osk.last_shift_tap = Some(now);
                self.osk_relatch()?;
            }
            Act::Ctrl => {
                self.osk.ctrl = !self.osk.ctrl;
                self.osk_relatch()?;
            }
            Act::Alt => {
                self.osk.alt = !self.osk.alt;
                self.osk_relatch()?;
            }
            Act::Super => {
                self.osk.sup = !self.osk.sup;
                self.osk_relatch()?;
            }
            Act::Page => {
                self.osk.symbols = !self.osk.symbols;
                self.osk.let_go();
                self.osk_relatch()?;
            }
            Act::Hide | Act::Layout(_) => {} // when the finger leaves
            act => {
                self.ensure_typing_target()?;
                self.osk_send(act)?;
            }
        }
        Ok(())
    }

    fn osk_up(&mut self, id: u64) -> AnyResult<()> {
        if self.osk.repeat.is_some_and(|(by, _)| by == id) {
            self.osk.repeat = None;
        }
        if self.osk.drag.is_some_and(|(by, ..)| by == id) {
            self.osk.drag = None;
            return Ok(());
        }
        let Some(at) = self.osk.pressed.iter().position(|&(held, _)| held == id) else { return Ok(()) };
        let (_, idx) = self.osk.pressed.remove(at);
        match self.osk_keys().get(idx).map(|k| k.act) {
            Some(Act::Hide) => self.hide_touch_keyboard(),
            Some(Act::Layout(compact)) => self.osk_pick_layout(compact),
            _ => Ok(()), // the tick gives the key its colour back
        }
    }

    fn osk_move(&mut self, id: u64, (x, y): (i32, i32)) -> AnyResult<()> {
        let Some((_, rx, ry, wx, wy)) = self.osk.drag.filter(|&(by, ..)| by == id) else { return Ok(()) };
        let pos = self.osk_clamped_pos(wx + x - rx, wy + y - ry);
        if Some(pos) != self.osk.pos {
            self.osk.pos = Some(pos);
            if let Some(window) = self.osk.window {
                self.conn.configure_window(
                    window,
                    &ConfigureWindowAux::new().x(i32::from(pos.0)).y(i32::from(pos.1)),
                )?;
                self.conn.flush()?;
            }
        }
        Ok(())
    }

    /// Give keys their colour back and repeat a held Backspace, arrow or Space.
    /// Returns true when it acted.
    pub(crate) fn touch_keyboard_tick(&mut self) -> AnyResult<bool> {
        let now = Instant::now();
        if self.osk.deadline().is_none_or(|at| now < at) {
            return Ok(false);
        }
        let done: Vec<usize> = self.osk.pops.iter()
            .filter(|&&(idx, until)| until <= now && !self.osk.held(idx))
            .map(|&(idx, _)| idx)
            .collect();
        self.osk.pops.retain(|(idx, _)| !done.contains(idx));
        for idx in done {
            self.osk_redraw_key(idx)?;
        }
        if let Some((id, _)) = self.osk.repeat.filter(|&(_, at)| at <= now) {
            // A lost release of the mouse must not repeat forever.
            if id == MOUSE {
                let pointer = self.conn.query_pointer(self.root)?.reply()?;
                if u16::from(pointer.mask) & u16::from(KeyButMask::BUTTON1) == 0 {
                    self.osk_up(MOUSE)?;
                    return Ok(true);
                }
            }
            self.osk.repeat = None;
            let held = self.osk.pressed.iter().find(|&&(by, _)| by == id).map(|&(_, idx)| idx);
            if let Some(act) = held.and_then(|idx| self.osk_keys().get(idx).map(|k| k.act)) {
                self.osk_send(act)?;
                self.osk.repeat = Some((id, now + REPEAT_RATE));
            }
        }
        self.conn.flush()?;
        Ok(true)
    }

    fn osk_relatch(&mut self) -> AnyResult<()> {
        self.redraw_touch_keyboard()?;
        self.conn.flush()?;
        Ok(())
    }

    fn osk_release_modifiers(&mut self) -> AnyResult<()> {
        self.osk.ctrl = false;
        self.osk.alt = false;
        self.osk.sup = false;
        self.osk.shift = Latch::Off;
        Ok(())
    }

    // ------------------------------------------------------------- XTEST

    fn osk_keymap(&mut self) -> AnyResult<&(u8, usize, Vec<u32>)> {
        if self.osk.keymap.is_none() {
            let setup = self.conn.setup();
            let min = setup.min_keycode;
            let count = setup.max_keycode.saturating_sub(min).saturating_add(1);
            let mapping = self.conn.get_keyboard_mapping(min, count)?.reply()?;
            self.osk.keymap = Some((min, usize::from(mapping.keysyms_per_keycode), mapping.keysyms));
        }
        Ok(self.osk.keymap.as_ref().unwrap())
    }

    /// The keycode for a keysym and whether Shift selects it (column 1).
    fn osk_lookup(&mut self, keysym: u32) -> AnyResult<Option<(u8, bool)>> {
        let (min, per, syms) = self.osk_keymap()?;
        let (min, per) = (*min, (*per).max(1));
        let mut found = None;
        for (i, chunk) in syms.chunks(per).enumerate() {
            if chunk.first() == Some(&keysym) {
                found = Some((min.saturating_add(i as u8), false));
                break;
            }
            if found.is_none() && chunk.get(1) == Some(&keysym) {
                found = Some((min.saturating_add(i as u8), true));
            }
        }
        if found.is_some() {
            return Ok(found);
        }
        // Not in the layout: borrow an unused keycode for it, as xdotool does.
        let spare = syms
            .chunks(per)
            .enumerate()
            .rev()
            .find(|(_, chunk)| chunk.iter().all(|&s| s == 0))
            .map(|(i, _)| min.saturating_add(i as u8));
        let Some(code) = spare else { return Ok(None) };
        let mut row = vec![0u32; per];
        row[0] = keysym;
        if per > 1 {
            row[1] = keysym;
        }
        self.conn.change_keyboard_mapping(1, code, per as u8, &row)?;
        self.conn.sync()?;
        self.osk.keymap = None;
        Ok(Some((code, false)))
    }

    fn osk_fake(&self, press: bool, code: u8) -> AnyResult<()> {
        let kind = if press { KEY_PRESS_EVENT } else { KEY_RELEASE_EVENT };
        self.conn.xtest_fake_input(kind, code, CURRENT_TIME, self.root, 0, 0, 0)?;
        Ok(())
    }

    fn osk_send(&mut self, act: Act) -> AnyResult<()> {
        let shifted = self.osk.shift != Latch::Off;
        let (keysym, extra_shift) = match act {
            Act::Char(a, b) => {
                let ch = if shifted { b } else { a };
                (char_keysym(ch), false)
            }
            Act::Key(sym) => (sym, shifted),
            _ => return Ok(()),
        };
        let Some((code, needs_shift)) = self.osk_lookup(keysym)? else {
            return Ok(());
        };
        let mut mods = Vec::new();
        if self.osk.ctrl {
            mods.push(XK_CONTROL_L);
        }
        if self.osk.alt {
            mods.push(XK_ALT_L);
        }
        if self.osk.sup {
            mods.push(XK_SUPER_L);
        }
        if needs_shift || extra_shift {
            mods.push(XK_SHIFT_L);
        }
        let mut mod_codes = Vec::new();
        for m in mods {
            if let Some((mc, _)) = self.osk_lookup(m)? {
                mod_codes.push(mc);
            }
        }
        for &mc in &mod_codes {
            self.osk_fake(true, mc)?;
        }
        self.osk_fake(true, code)?;
        self.osk_fake(false, code)?;
        for &mc in mod_codes.iter().rev() {
            self.osk_fake(false, mc)?;
        }
        let before = self.osk.typed.clone();
        let combined = self.osk.ctrl || self.osk.alt || self.osk.sup;
        note_typed(&mut self.osk.typed, act, shifted, combined);
        // One-shot latches end after a real key.
        let relatch = self.osk.ctrl || self.osk.alt || self.osk.sup || self.osk.shift == Latch::Once;
        self.osk.ctrl = false;
        self.osk.alt = false;
        self.osk.sup = false;
        if self.osk.shift == Latch::Once {
            self.osk.shift = Latch::Off;
        }
        if relatch {
            self.redraw_touch_keyboard()?;
        } else if self.osk.typed != before {
            self.osk_redraw_typed()?;
        }
        self.conn.flush()?;
        Ok(())
    }
}

fn char_keysym(ch: char) -> u32 {
    match ch {
        ' ' => 0x20,
        c if (c as u32) < 0x100 => c as u32,
        c => 0x0100_0000 | c as u32,
    }
}

/// The topbar's keyboard toggle icon.
pub(crate) fn draw_keyboard_icon(c: &mut Canvas, cx: i32, cy: i32, active: bool) {
    let body = if active { MINT_LIGHT } else { Color::rgb(175, 218, 245) };
    let s = TOPBAR_ICON_SIZE;
    if active {
        c.draw_round_rect(cx - s / 2 - 4, cy - s / 2 - 4, s + 8, s + 8, 8, Color::rgba(160, 238, 220, 60));
    }
    c.draw_round_rect(cx - s / 2, cy - s / 2, s, s, 5, body);
    crate::draw_helpers::draw_topbar_keyboard_glyph(c, cx, cy);
}
