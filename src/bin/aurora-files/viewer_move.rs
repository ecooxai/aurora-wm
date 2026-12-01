//! A tap followed by a held, moving second press moves a frameless media window.
use super::*;

const TAP_MS: u32 = 450;
const SLOP: i32 = 5;

type Point = (i32, i32);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Pointer,
    Touch(u64),
}

impl Source {
    fn same_device(self, other: Self) -> bool {
        match (self, other) {
            (Self::Touch(a), Self::Touch(b)) => a >> 32 == b >> 32,
            _ => self == other,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Down,
    Motion,
    Up,
}

#[derive(Clone, Copy)]
struct Sample {
    input: Window,
    source: Source,
    phase: Phase,
    time: u32,
    local: Point,
    root: Point,
}

impl Sample {
    fn from_event(event: &Event) -> Option<Self> {
        if let Some((window, phase, id, x, y, time)) = media_controls::touch_sample(event) {
            let ev = match event {
                Event::XinputTouchBegin(ev)
                | Event::XinputTouchUpdate(ev)
                | Event::XinputTouchEnd(ev) => ev,
                _ => return None,
            };
            return Some(Self {
                input: window,
                source: Source::Touch(id),
                time,
                local: (x, y),
                root: (media_controls::ui_coord(ev.root_x >> 16), media_controls::ui_coord(ev.root_y >> 16)),
                phase: match phase {
                    0 => Phase::Down,
                    1 => Phase::Motion,
                    _ => Phase::Up,
                },
            });
        }
        let (phase, input, x, y, rx, ry, time) = match event {
            Event::ButtonPress(e) if e.detail == 1 => (
                Phase::Down,
                e.event,
                e.event_x,
                e.event_y,
                e.root_x,
                e.root_y,
                e.time,
            ),
            Event::ButtonRelease(e) if e.detail == 1 => (
                Phase::Up,
                e.event,
                e.event_x,
                e.event_y,
                e.root_x,
                e.root_y,
                e.time,
            ),
            Event::MotionNotify(e) if u16::from(e.state) & u16::from(KeyButMask::BUTTON1) != 0 => (
                Phase::Motion,
                e.event,
                e.event_x,
                e.event_y,
                e.root_x,
                e.root_y,
                e.time,
            ),
            _ => return None,
        };
        Some(Self {
            input,
            phase,
            time,
            source: Source::Pointer,
            local: (i32::from(x), i32::from(y)),
            root: (media_controls::ui_coord(scale::px(i32::from(rx))),
                   media_controls::ui_coord(scale::px(i32::from(ry)))),
        })
    }
}

fn near(a: Point, b: Point, slop: i32) -> bool {
    (a.0 - b.0).abs().max((a.1 - b.1).abs()) <= slop
}

#[derive(Clone, Copy)]
struct Press {
    down: Sample,
    repeated: bool,
    moved: bool,
    last_move: u32,
}

#[derive(Debug, PartialEq, Eq)]
enum Action {
    Pass,
    Consume,
    PointerMove(Point),
    TouchMove(Point),
}

#[derive(Default)]
pub(super) struct State {
    tap: Option<Sample>,
    press: Option<Press>,
    contacts: Vec<u64>,
    last_touch: Option<Sample>,
}

impl State {
    fn observe(&mut self, s: Sample, picture: bool) -> Action {
        if let Source::Touch(id) = s.source {
            self.last_touch = Some(s);
            match s.phase {
                Phase::Down => {
                    if !self.contacts.contains(&id) {
                        self.contacts.push(id);
                    }
                    if self.contacts.len() != 1 {
                        self.press = None;
                        self.tap = None;
                        return Action::Pass;
                    }
                }
                Phase::Up => self.contacts.retain(|&contact| contact != id),
                Phase::Motion => {}
            }
        } else if self.last_touch.is_some_and(|t| {
            s.input == t.input && s.time.wrapping_sub(t.time) <= 35 && near(s.local, t.local, 3)
        }) {
            return Action::Consume;
        }
        if s.phase == Phase::Down {
            let repeated = self.tap.take().is_some_and(|t| {
                t.input == s.input
                    && s.source.same_device(t.source)
                    && s.time.wrapping_sub(t.time) <= TAP_MS
                    && near(s.local, t.local, 8)
            });
            self.press = picture.then_some(Press {
                down: s,
                repeated,
                moved: false,
                last_move: s.time,
            });
            return Action::Pass;
        }
        let Some(p) = self.press.as_mut() else {
            return Action::Pass;
        };
        if s.source != p.down.source || s.input != p.down.input {
            return Action::Pass;
        }
        if s.phase == Phase::Up {
            let p = self.press.take().unwrap();
            if p.repeated && p.moved {
                return if s.source == Source::Pointer {
                    Action::Consume
                } else {
                    Action::TouchMove((s.root.0 - p.down.local.0, s.root.1 - p.down.local.1))
                };
            }
            if !p.moved
                && !p.repeated
                && picture
                && near(s.local, p.down.local, SLOP)
                && s.time.wrapping_sub(p.down.time) <= TAP_MS
            {
                self.tap = Some(s);
            }
            return Action::Pass;
        }
        let was_moving = p.moved;
        p.moved |= !near(s.root, p.down.root, SLOP);
        if !p.repeated {
            return Action::Pass;
        }
        if !p.moved {
            return Action::Consume;
        }
        match s.source {
            Source::Pointer if !was_moving => {
                Action::PointerMove((s.root.0 - p.down.local.0, s.root.1 - p.down.local.1))
            }
            Source::Touch(_) if !was_moving || s.time.wrapping_sub(p.last_move) >= 16 => {
                p.last_move = s.time;
                Action::TouchMove((s.root.0 - p.down.local.0, s.root.1 - p.down.local.1))
            }
            _ => Action::Consume,
        }
    }
}

impl App {
    pub(super) fn handle_viewer_move(&mut self, event: &Event) -> AnyResult<bool> {
        let reset = match event {
            Event::FocusOut(e) => Some(e.event),
            Event::UnmapNotify(e) => Some(e.window),
            Event::DestroyNotify(e) => Some(e.window),
            _ => None,
        };
        if let Some(win) = reset {
            if self.img_win.as_ref().is_some_and(|v| v.window == win)
                || self.video_win.as_ref().is_some_and(|v| v.is_top_level(win))
            {
                self.viewer_move = State::default();
            }
            return Ok(false);
        }
        let Some(s) = Sample::from_event(event) else {
            return Ok(false);
        };
        let (x, y) = s.local;
        let image = self.img_win.as_ref().filter(|v| v.window == s.input);
        let target = if let Some(v) = image {
            let state = &v.state;
            let w = i32::from(v.width);
            Some((
                v.window,
                !state.crop_mode
                    && !state.menu_open
                    && state.ctx_menu.is_none()
                    && (0..w).contains(&x)
                    && (0..state.media_height(i32::from(v.height))).contains(&y)
                    && media_controls::chrome_hit(x, y, w, state.controls).is_none(),
            ))
        } else {
            self.video_win
                .as_ref()
                .and_then(|v| v.move_target(s.input, x, y))
        };
        let Some((window, picture)) = target else {
            if s.phase == Phase::Down {
                self.viewer_move = State::default();
            }
            return Ok(false);
        };
        match self.viewer_move.observe(s, picture) {
            Action::Pass => return Ok(false),
            Action::Consume => return Ok(true),
            Action::PointerMove((x, y)) => {
                // Aurora anchors EWMH moves at the live pointer. Apply the motion
                // that crossed the threshold first, including a single large step.
                self.conn.0
                    .configure_window(window, &ConfigureWindowAux::new().x(x * 2).y(y * 2))?;
                let atom = self
                    .conn
                    .intern_atom(false, b"_NET_WM_MOVERESIZE")?
                    .reply()?
                    .atom;
                let message = ClientMessageEvent::new(
                    32,
                    window,
                    atom,
                    [
                        (s.root.0 * 2) as u32,
                        (s.root.1 * 2) as u32,
                        8,
                        1,
                        1,
                    ],
                );
                self.conn.ungrab_pointer(s.time)?;
                self.conn.send_event(
                    false,
                    self.root,
                    EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                    message,
                )?;
            }
            Action::TouchMove((x, y)) => {
                // XI2 direct touch has no guaranteed core button grab. Retain the
                // contact and request the top-level position from its window manager.
                self.conn.0
                    .configure_window(window, &ConfigureWindowAux::new().x(x * 2).y(y * 2))?;
            }
        }
        self.conn.flush()?;
        if let Some(v) = self.img_win.as_mut().filter(|v| v.window == window) {
            v.state.press = None;
            v.state.panning = None;
            v.state.gesture.clear();
            if self
                .file_drag
                .as_ref()
                .is_some_and(|d| d.src_win == window && !d.started)
            {
                self.file_drag = None;
            }
        } else if let Some(v) = self.video_win.as_mut() {
            v.cancel_picture_press();
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(source: Source, phase: Phase, time: u32, x: i32, y: i32) -> Sample {
        Sample {
            input: 27,
            source,
            phase,
            time,
            local: (x, y),
            root: (x + 100, y + 50),
        }
    }

    fn tap(state: &mut State, source: Source, at: u32) {
        assert_eq!(
            state.observe(sample(source, Phase::Down, at, 40, 40), true),
            Action::Pass
        );
        assert_eq!(
            state.observe(sample(source, Phase::Up, at.wrapping_add(20), 40, 40), true),
            Action::Pass
        );
    }

    #[test]
    fn second_press_can_be_held_before_moving_and_does_not_click_on_release() {
        let mut state = State::default();
        tap(&mut state, Source::Pointer, u32::MAX - 32);
        assert_eq!(
            state.observe(sample(Source::Pointer, Phase::Down, 25, 42, 40), true),
            Action::Pass
        );
        assert_eq!(
            state.observe(sample(Source::Pointer, Phase::Motion, 500, 45, 41), true),
            Action::Consume
        );
        assert_eq!(
            state.observe(sample(Source::Pointer, Phase::Motion, 900, 48, 40), true),
            Action::PointerMove((106, 50))
        );
        assert_eq!(
            state.observe(sample(Source::Pointer, Phase::Motion, 915, 59, 43), true),
            Action::Consume
        );
        assert_eq!(
            state.observe(sample(Source::Pointer, Phase::Up, 1000, 61, 44), true),
            Action::Consume
        );
    }

    #[test]
    fn single_drags_and_unrelated_clicks_keep_their_native_action() {
        let mut state = State::default();
        for (at, x, picture) in [
            (10, 40, true),
            (100, 40, false),
            (200, 85, true),
            (900, 40, true),
        ] {
            assert_eq!(
                state.observe(sample(Source::Pointer, Phase::Down, at, x, 40), picture),
                Action::Pass
            );
            assert_eq!(
                state.observe(
                    sample(Source::Pointer, Phase::Motion, at + 14, x + 9, 40),
                    picture
                ),
                Action::Pass
            );
            assert_eq!(
                state.observe(
                    sample(Source::Pointer, Phase::Up, at + 25, x + 9, 40),
                    picture
                ),
                Action::Pass
            );
            tap(&mut state, Source::Pointer, at + 35);
        }
    }

    #[test]
    fn multi_contact_cancels_and_touch_motion_keeps_the_pressed_anchor() {
        let mut state = State::default();
        let a = Source::Touch(1);
        let b = Source::Touch(2);
        tap(&mut state, a, 100);
        state.observe(sample(b, Phase::Down, 160, 40, 40), true);
        assert_eq!(
            state.observe(sample(a, Phase::Down, 165, 50, 40), true),
            Action::Pass
        );
        assert_eq!(
            state.observe(sample(b, Phase::Motion, 190, 60, 40), true),
            Action::Pass
        );
        state.observe(sample(b, Phase::Up, 200, 60, 40), true);
        state.observe(sample(a, Phase::Up, 210, 50, 40), true);
        tap(&mut state, a, 400);
        state.observe(sample(b, Phase::Down, 460, 41, 40), true);
        assert_eq!(
            state.observe(sample(b, Phase::Motion, 480, 51, 44), true),
            Action::TouchMove((110, 54))
        );
        assert_eq!(
            state.observe(sample(b, Phase::Up, 485, 60, 45), true),
            Action::TouchMove((119, 55))
        );
        assert_eq!(
            state.observe(sample(Source::Pointer, Phase::Up, 485, 60, 45), true),
            Action::Consume
        );
    }
}
