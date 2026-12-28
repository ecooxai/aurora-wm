//! Fingers on the Files window and the text window. A drag scrolls what is
//! under it, a tap clicks, and a drag after holding still acts like the mouse
//! (select text, drag a file out).
use super::*;
use std::collections::VecDeque;
use x11rb::protocol::xinput::TouchBeginEvent;

const DRAG_START: i32 = 8;
const HOLD: Duration = Duration::from_millis(450);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Area {
    Files,
    Sidebar,
    Terminal,
    Viewer,
    TextWindow,
}

impl Area {
    /// Finger travel for one scroll step.
    fn unit(self) -> i32 {
        match self {
            Area::Files => ROW_H,
            Area::Sidebar => 32,
            Area::Terminal => CELL_H,
            Area::Viewer | Area::TextWindow => text_edit::LINE_H,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// Tap, scroll or hold: not known yet.
    Waiting(Area),
    Scrolling(Area),
    /// Every event is passed on as a mouse event.
    Mouse,
}

#[derive(Debug, PartialEq, Eq)]
enum Step {
    None,
    Scroll(Area, i32),
    /// Held still before moving: press at the start, then follow.
    Grab,
    Follow,
}

struct Touch {
    id: u64,
    start: (i32, i32),
    last_y: i32,
    rest: i32,
    began: Instant,
    phase: Phase,
}

impl Touch {
    fn advance(&mut self, x: i32, y: i32, now: Instant) -> Step {
        if let Phase::Waiting(area) = self.phase {
            if (x - self.start.0).abs() <= DRAG_START && (y - self.start.1).abs() <= DRAG_START {
                return Step::None;
            }
            if now.duration_since(self.began) >= HOLD {
                self.phase = Phase::Mouse;
                return Step::Grab;
            }
            self.phase = Phase::Scrolling(area);
        }
        let Phase::Scrolling(area) = self.phase else { return Step::Follow; };
        self.rest += self.last_y - y;
        self.last_y = y;
        let steps = self.rest / area.unit();
        self.rest -= steps * area.unit();
        if steps == 0 { Step::None } else { Step::Scroll(area, steps) }
    }
}

#[derive(Default)]
pub(super) struct Finger {
    touch: Option<Touch>,
    /// Latest contact, to drop the core events some servers send alongside.
    last: Option<(Window, u32, i32, i32)>,
}

fn scrolled(position: usize, steps: i32, max: usize) -> usize {
    position.saturating_add_signed(steps as isize).min(max)
}

fn pointer_event(ev: &TouchBeginEvent, x: i32, y: i32, state: KeyButMask) -> ButtonPressEvent {
    ButtonPressEvent {
        response_type: BUTTON_PRESS_EVENT,
        detail: 1,
        sequence: 0,
        time: ev.time,
        root: ev.root,
        event: ev.event,
        child: x11rb::NONE,
        root_x: scale::lg(ev.root_x >> 16) as i16,
        root_y: scale::lg(ev.root_y >> 16) as i16,
        event_x: x as i16,
        event_y: y as i16,
        state,
        same_screen: true,
    }
}

fn motion(press: ButtonPressEvent) -> Event {
    Event::MotionNotify(MotionNotifyEvent {
        response_type: MOTION_NOTIFY_EVENT,
        detail: Motion::NORMAL,
        sequence: 0,
        time: press.time,
        root: press.root,
        event: press.event,
        child: press.child,
        root_x: press.root_x,
        root_y: press.root_y,
        event_x: press.event_x,
        event_y: press.event_y,
        state: KeyButMask::BUTTON1,
        same_screen: true,
    })
}

impl App {
    fn touch_area(&self, window: Window, x: i32, y: i32) -> Option<Area> {
        if self.txt_win.as_ref().is_some_and(|win| win.window == window) {
            return (y >= TXT_TOP_BAR).then_some(Area::TextWindow);
        }
        if self.edit_prompt.is_some() || self.folder_tabs_open || self.sort_open || self.more_open
            || self.file_menu.is_some() || self.image_menu.is_some() {
            return None;
        }
        let (_, ty, _, th) = self.terminal_rect();
        if th > 0 && y >= ty {
            return (y >= ty + TAB_BAR_H).then_some(Area::Terminal);
        }
        let (_, cy, _, ch) = self.content_rect();
        if !(cy..cy + ch).contains(&y) { return None; }
        if x < SIDEBAR_W { return Some(Area::Sidebar); }
        match &self.viewer {
            None => Some(Area::Files),
            Some(Viewer::Text(_)) => Some(Area::Viewer),
            Some(_) => None,
        }
    }

    fn touch_scroll(&mut self, area: Area, steps: i32, (x, y): (i32, i32)) {
        match area {
            Area::Files => {
                let max = self.entries.len().saturating_sub(self.visible_rows());
                self.scroll = scrolled(self.scroll, steps, max);
            }
            Area::Sidebar => {
                let max = self.places.len().saturating_sub(self.sidebar_rows());
                self.sidebar_scroll = scrolled(self.sidebar_scroll, steps, max);
            }
            Area::Terminal => {
                let Some(tab) = self.tabs.get_mut(self.active_tab) else { return; };
                if tab.mouse_enabled || tab.alternate_screen {
                    // The program scrolls itself: one wheel click per step.
                    let button = if steps > 0 { 5 } else { 4 };
                    for _ in 0..steps.unsigned_abs().min(20) {
                        self.terminal_wheel(x, y, button, 1, 0);
                    }
                } else {
                    tab.scroll_view(-steps);
                }
            }
            Area::Viewer => if let Some(Viewer::Text(text)) = self.viewer.as_mut() {
                text.scroll = scrolled(text.scroll, steps, text.lines.len().saturating_sub(4));
            }
            Area::TextWindow => if let Some(win) = self.txt_win.as_mut() {
                win.text.scroll = scrolled(win.text.scroll, steps, win.text.lines.len().saturating_sub(4));
                win.dirty = true;
            }
        }
    }

    /// Consumes touches on the two scrolling windows, queueing the mouse
    /// events that a tap or a held finger stands for.
    pub(super) fn handle_touch(&mut self, event: &Event, queue: &mut VecDeque<Event>) -> bool {
        let core = match event {
            Event::ButtonPress(ev) | Event::ButtonRelease(ev) if ev.detail == 1 =>
                Some((ev.event, ev.time, ev.event_x, ev.event_y)),
            Event::MotionNotify(ev) => Some((ev.event, ev.time, ev.event_x, ev.event_y)),
            _ => None,
        };
        if let (Some((window, time, x, y)), Some((w, t, tx, ty))) = (core, self.finger.last) {
            return window == w && time.wrapping_sub(t) <= 35
                && (i32::from(x) - tx).abs() <= 3 && (i32::from(y) - ty).abs() <= 3;
        }
        let (phase, ev) = match event {
            Event::XinputTouchBegin(ev) => (0, ev),
            Event::XinputTouchUpdate(ev) => (1, ev),
            Event::XinputTouchEnd(ev) => (2, ev),
            _ => return false,
        };
        if ev.event != self.window && self.txt_win.as_ref().is_none_or(|win| win.window != ev.event) {
            return false;
        }
        let id = u64::from(ev.sourceid) << 32 | u64::from(ev.detail);
        let (x, y) = (scale::lg(ev.event_x >> 16), scale::lg(ev.event_y >> 16));
        self.finger.last = Some((ev.event, ev.time, x, y));
        let press = |x, y| pointer_event(ev, x, y, KeyButMask::default());
        let release = |x, y| Event::ButtonRelease(ButtonReleaseEvent {
            response_type: BUTTON_RELEASE_EVENT, ..pointer_event(ev, x, y, KeyButMask::BUTTON1)
        });
        if phase == 0 {
            if self.finger.touch.is_some() { return true; } // one finger at a time
            let area = self.touch_area(ev.event, x, y);
            if area.is_none() { queue.push_back(Event::ButtonPress(press(x, y))); }
            self.finger.touch = Some(Touch {
                id, start: (x, y), last_y: y, rest: 0, began: Instant::now(),
                phase: area.map_or(Phase::Mouse, Phase::Waiting),
            });
            return true;
        }
        let Some(touch) = self.finger.touch.as_mut().filter(|touch| touch.id == id) else { return true; };
        let start = touch.start;
        let step = touch.advance(x, y, Instant::now());
        match step {
            Step::None => {}
            Step::Scroll(area, steps) => self.touch_scroll(area, steps, start),
            Step::Grab => {
                queue.push_back(Event::ButtonPress(press(start.0, start.1)));
                queue.push_back(motion(press(x, y)));
            }
            Step::Follow => queue.push_back(motion(press(x, y))),
        }
        if phase == 2 {
            match self.finger.touch.take().map(|touch| touch.phase) {
                Some(Phase::Waiting(_)) => {
                    queue.push_back(Event::ButtonPress(press(start.0, start.1)));
                    queue.push_back(release(start.0, start.1));
                }
                Some(Phase::Mouse) => queue.push_back(release(x, y)),
                _ => {}
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(began: Instant) -> Touch {
        Touch { id: 1, start: (50, 300), last_y: 300, rest: 0, began, phase: Phase::Waiting(Area::Files) }
    }

    #[test]
    fn a_quick_drag_scrolls_rows_with_the_finger() {
        let now = Instant::now();
        let mut t = touch(now);
        assert_eq!(t.advance(52, 295, now), Step::None);
        assert_eq!(t.phase, Phase::Waiting(Area::Files)); // still a tap
        assert_eq!(t.advance(52, 300 - 2 * ROW_H, now), Step::Scroll(Area::Files, 2));
        assert_eq!(t.advance(52, 300, now), Step::Scroll(Area::Files, -2));
        assert_eq!(t.phase, Phase::Scrolling(Area::Files));
        assert_eq!((scrolled(1, -3, 9), scrolled(8, 5, 9)), (0, 9));
    }

    #[test]
    fn moving_after_a_hold_acts_like_the_mouse() {
        let now = Instant::now();
        let mut t = touch(now);
        assert_eq!(t.advance(90, 300, now + HOLD), Step::Grab);
        assert_eq!(t.advance(95, 400, now + HOLD), Step::Follow);
    }
}
