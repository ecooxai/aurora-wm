//! Input shared by image and video windows. Coordinates are logical pixels.
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xinput::{self, ConnectionExt as _};
use x11rb::protocol::xproto::Window;

pub const CONTROL_H: i32 = 44;
pub const CONTROL_W: i32 = CONTROL_H * 4;
pub const OVERLAY: super::Color = super::Color::rgba(0, 0, 0, 128);
pub const COMPACT_DETAILS_WIDTH: u16 = 320;
const ZOOM_FEEDBACK_DURATION: Duration = Duration::from_millis(1000);
const ZOOM_STOP_DURATION: Duration = Duration::from_secs(3);

/// Input-driven stops at whole source-pixel magnifications. No timer moves the view.
#[derive(Default)]
pub struct ZoomStops {
    hold: Option<(f32, bool, Instant)>, // magnification, increasing, deadline
}

impl ZoomStops {
    pub fn clear(&mut self) { self.hold = None; }

    pub fn held_direction(&self, current: f32, now: Instant) -> Option<bool> {
        self.hold.and_then(|(mark, increasing, until)|
            (current == mark && now < until).then_some(increasing))
    }

    fn limit(&mut self, current: f32, target: f32, now: Instant) -> f32 {
        if target == current || !target.is_finite() || target <= 0. { return current; }
        let increasing = target > current;
        if self.held_direction(current, now) == Some(increasing) { return current; }
        self.clear();
        let mark = if increasing { current.floor() + 1. } else { current.ceil() - 1. };
        let crossed = if increasing { mark <= target } else { mark >= target };
        if mark >= 1. && crossed {
            self.hold = Some((mark, increasing, now + ZOOM_STOP_DURATION));
            mark
        } else {
            target
        }
    }

    pub fn step(&mut self, current: f32, direction: i32, now: Instant) -> f32 {
        self.limit(current, stepped(current, direction), now)
    }
}

/// A user zoom owns one deadline, independent of the information overlay.
#[derive(Default)]
pub struct ZoomFeedback {
    until: Option<Instant>,
}

impl ZoomFeedback {
    /// Return whether the held percentage must be drawn again. Repeated input
    /// while it is already visible only updates its disappearance deadline.
    pub fn refresh(&mut self, now: Instant) -> bool {
        let redraw = !self.visible(now);
        self.until = Some(now + ZOOM_FEEDBACK_DURATION);
        redraw
    }

    pub fn changed(&mut self, before: f32, after: f32, now: Instant) -> bool {
        if before == after || !after.is_finite() || after <= 0. { return false; }
        self.refresh(now);
        true
    }

    pub fn visible(&self, now: Instant) -> bool {
        self.until.is_some_and(|until| now < until)
    }

    /// Return true once so an idle or paused viewer repaints at expiry.
    pub fn expire(&mut self, now: Instant) -> bool {
        if self.until.is_some_and(|until| now >= until) {
            self.clear();
            true
        } else { false }
    }

    pub fn clear(&mut self) { self.until = None; }
}

/// A small device-pixel overlay centered on the same full picture area as Fit.
pub fn zoom_feedback_rect(pixels: (u16, u16)) -> (i32, i32, u16, u16) {
    let (w, h) = (pixels.0.min(216).max(1), pixels.1.min(88).max(1));
    ((i32::from(pixels.0) - i32::from(w)) / 2,
     (i32::from(pixels.1) - i32::from(h)) / 2, w, h)
}

pub fn draw_zoom_feedback(c: &mut super::Canvas, font: &rusttype::Font<'static>,
                          geometry: &DisplayGeometry) {
    let (x, y, w, h) = zoom_feedback_rect((c.pw, c.ph));
    let (x, y, w, h) = (ui_coord(x), ui_coord(y), i32::from(ui_len(w)), i32::from(ui_len(h)));
    c.draw_round_rect(x, y, w, h, 14, OVERLAY);
    c.draw_text_center(font, &geometry.zoom_percent(), x + w / 2, y + (h - 22) / 2,
                       18., super::Color::rgb(250, 250, 250));
}

/// One viewer UI unit is always two native X pixels, independent of desktop
/// settings. Native image and video samples use device pixels directly.
pub fn ui_len(pixels: u16) -> u16 { pixels.div_ceil(2) }
pub fn ui_coord(pixels: i32) -> i32 { pixels.div_euclid(2) }
pub fn physical_len(units: i32) -> u16 { (units * 2).clamp(1, i32::from(u16::MAX)) as u16 }
pub fn desktop_size(width: u16, height: u16) -> (u16, u16) {
    let physical = |v: u16| super::scale::px_len(u32::from(v)).min(u32::from(u16::MAX)) as u16;
    (physical(width), physical(height))
}

/// Display units use decimal bytes for file sizes and decimal bits for stream rates.
pub fn file_size(bytes: Option<u64>) -> String {
    match bytes {
        None => "Size unavailable".into(),
        Some(n) if n >= 1_000_000_000 => format!("{:.2} GB", n as f64 / 1e9),
        Some(n) if n >= 1_000_000 => format!("{:.1} MB", n as f64 / 1e6),
        Some(n) if n >= 1_000 => format!("{:.1} kB", n as f64 / 1e3),
        Some(n) => format!("{n} B"),
    }
}

/// Unclipped device pixels and their scale relative to the image being drawn.
pub struct DisplayGeometry {
    reference: (u32, u32),
    pub size: (u64, u64),
    magnification: f64,
}

impl DisplayGeometry {
    pub fn at_scale(reference: (u32, u32), magnification: f64) -> Self {
        let pixels = |n| (f64::from(n) * magnification).round().max(1.) as u64;
        Self { reference, size: (pixels(reference.0), pixels(reference.1)), magnification }
    }

    pub fn zoom_label(&self, manual: bool) -> String {
        let mode = if manual { "Zoom" } else { "Fit" };
        format!("{mode} {}", self.zoom_percent())
    }

    pub fn zoom_percent(&self) -> String {
        let percent = (self.magnification * 1000.).round() / 10.;
        format!("{percent}%")
    }

    pub fn scale(&self) -> f32 { self.magnification as f32 }

    pub fn dimensions(&self, encoded: (u32, u32), width: u16) -> String {
        let reference = if encoded != self.reference {
            format!(" · Ref {}×{}", self.reference.0, self.reference.1)
        } else { String::new() };
        if width < COMPACT_DETAILS_WIDTH {
            format!("{}×{} -> {}×{} px{reference}", encoded.0, encoded.1, self.size.0, self.size.1)
        } else {
            format!("Source {}×{}   ·   Display {}×{} px{reference}", encoded.0, encoded.1, self.size.0, self.size.1)
        }
    }
}

pub fn file_summary(zoom: &str, format: &str, size: Option<u64>, name: &std::path::Path) -> String {
    let name = name.file_name().unwrap_or_default().to_string_lossy();
    format!("{zoom} · {format} · {} · {name}", file_size(size))
}

/// Bound a row by actual font advance, including the ellipsis on a truncated line.
pub fn draw_detail(c: &mut super::Canvas, font: &rusttype::Font<'static>, text: &str,
                   x: i32, y: i32, color: super::Color) {
    use rusttype::{point, Scale};
    let size = 12.;
    let available = i32::from(c.width) - x - 10;
    if super::measure_text(font, text, size) <= available {
        c.draw_text(font, text, x, y, size, color);
        return;
    }
    let budget = available - super::measure_text(font, "…", size);
    if budget < 0 { return; }
    let scale = Scale::uniform(size);
    let mut end = 0;
    for ((offset, ch), glyph) in text.char_indices().zip(crate::japanese::layout(font, text, scale, point(0., 0.))) {
        if glyph.position().x + glyph.unpositioned().h_metrics().advance_width > budget as f32 {
            break;
        }
        end = offset + ch.len_utf8();
    }
    c.draw_text(font, &format!("{}…", &text[..end]), x, y, size, color);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Chrome {
    Hide,
    Menu,
    Maximize,
    Close,
    Reveal,
}
pub fn chrome_hit(x: i32, y: i32, width: i32, visible: bool) -> Option<Chrome> {
    if !(0..CONTROL_H).contains(&y) || !(0..width).contains(&x) {
        return None;
    }
    let from_right = (width - 1 - x) / CONTROL_H;
    if !visible {
        return (from_right == 0).then_some(Chrome::Reveal);
    }
    [Chrome::Menu, Chrome::Close, Chrome::Maximize, Chrome::Hide]
        .get(from_right as usize)
        .copied()
}
pub fn draw_chrome(c: &mut super::Canvas, right: i32, visible: bool) {
    use super::canvas::Color;
    let count = if visible { 4 } else { 1 };
    let fg = Color::rgb(243, 248, 251);
    for i in 0..count {
        let x = right - CONTROL_H * (i + 1);
        let cx = x + CONTROL_H / 2;
        c.draw_round_rect(
            x + 3,
            3,
            CONTROL_H - 6,
            CONTROL_H - 6,
            12,
            OVERLAY,
        );
        if i == 0 {
            // The More button stays under the same finger when it reveals the UI.
            for dx in [-6, 0, 6] { c.draw_circle(cx + dx, 22, 2, fg); }
        } else {
            match i {
                1 => {
                    c.draw_line(cx - 6, 16, cx + 6, 28, 2, fg);
                    c.draw_line(cx + 6, 16, cx - 6, 28, 2, fg);
                }
                2 => {
                    c.draw_rect(cx - 7, 15, 14, 2, fg);
                    c.draw_rect(cx - 7, 27, 14, 2, fg);
                    c.draw_rect(cx - 7, 15, 2, 14, fg);
                    c.draw_rect(cx + 5, 15, 2, 14, fg);
                }
                _ => {
                    c.draw_line(cx - 6, 24, cx, 18, 2, fg);
                    c.draw_line(cx, 18, cx + 6, 24, 2, fg);
                }
            }
        }
    }
}

pub fn viewer_hint<C: Connection>(conn: &C, window: Window) -> super::AnyResult<()> {
    use x11rb::protocol::xproto::{ConnectionExt as _, PropMode};
    use x11rb::wrapper::ConnectionExt as _;
    let motif = conn.intern_atom(false, b"_MOTIF_WM_HINTS")?.reply()?.atom;
    conn.change_property32(PropMode::REPLACE, window, motif, motif, &[2, 0, 0, 0, 0])?;
    Ok(())
}
pub fn maximize<C: Connection>(conn: &C, root: Window, window: Window) -> super::AnyResult<()> {
    use x11rb::protocol::xproto::{ClientMessageEvent, ConnectionExt as _, EventMask};
    let state = conn.intern_atom(false, b"_NET_WM_STATE")?.reply()?.atom;
    let horiz = conn
        .intern_atom(false, b"_NET_WM_STATE_MAXIMIZED_HORZ")?
        .reply()?
        .atom;
    let vert = conn
        .intern_atom(false, b"_NET_WM_STATE_MAXIMIZED_VERT")?
        .reply()?
        .atom;
    let msg = ClientMessageEvent::new(32, window, state, [2, horiz, vert, 1, 0]);
    conn.send_event(
        false,
        root,
        EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT,
        msg,
    )?;
    conn.flush()?;
    Ok(())
}

pub fn touch_sample(event: &x11rb::protocol::Event) -> Option<(Window, u8, u64, i32, i32, u32)> {
    use x11rb::protocol::Event;
    let (phase, ev) = match event {
        Event::XinputTouchBegin(ev) => (0, ev),
        Event::XinputTouchUpdate(ev) => (1, ev),
        Event::XinputTouchEnd(ev) => (2, ev),
        _ => return None,
    };
    let id = (u64::from(ev.sourceid) << 32) | u64::from(ev.detail);
    Some((
        ev.event,
        phase,
        id,
        ui_coord(ev.event_x >> 16),
        ui_coord(ev.event_y >> 16),
        ev.time,
    ))
}

pub fn select_touch<C: Connection>(conn: &C, window: Window) -> bool {
    let enable = || -> super::AnyResult<()> {
        let version = conn.xinput_xi_query_version(2, 2)?.reply()?;
        if (version.major_version, version.minor_version) < (2, 2) {
            return Err("XI2.2 unavailable".into());
        }
        conn.xinput_xi_select_events(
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
    enable().is_ok()
}

pub fn stepped(scale: f32, direction: i32) -> f32 {
    let units = scale * 10.0;
    let step = if direction > 0 {
        (units + 0.0001).floor() + 1.0
    } else {
        (units - 0.0001).ceil() - 1.0
    };
    let next = step.clamp(1.0, 400.0) / 10.0;
    if (direction > 0 && next < scale) || (direction < 0 && next > scale) {
        scale
    } else {
        next
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GestureAction {
    None,
    Tap(i32, i32),
    Pan(i32, i32),
    Zoom(i32, i32, f32),
    ZoomHeld,
    Seek(i32, bool),
}

#[derive(Clone, Copy)]
enum Mode {
    Single { start: (i32, i32), moved: bool },
    Seek,
    Pinch { span: f32, scale: f32, applied: f32 },
    Consumed,
}
#[derive(Default)]
pub struct Gesture {
    points: Vec<(u64, i32, i32)>,
    mode: Option<Mode>,
    last_touch: Option<(u32, i32, i32)>,
}
impl Gesture {
    /// Wheel, keyboard, or explicit positioning can change scale during a pinch.
    pub fn rebase_pinch(&mut self, scale: f32) {
        if matches!(self.mode, Some(Mode::Pinch { .. })) {
            self.mode = Some(Mode::Pinch { span: self.pair().2.max(1.), scale, applied: scale });
        }
    }

    pub fn clear(&mut self) {
        self.points.clear();
        self.mode = None;
    }

    // Some X servers also send core mouse events for the primary contact.
    pub fn duplicate(&self, time: u32, x: i32, y: i32) -> bool {
        self.last_touch.is_some_and(|(t, tx, ty)| {
            time.wrapping_sub(t) <= 35 && (x - tx).abs() <= 3 && (y - ty).abs() <= 3
        })
    }

    fn pair(&self) -> (i32, i32, f32) {
        let (_, ax, ay) = self.points[0];
        let (_, bx, by) = self.points[1];
        (
            (ax + bx) / 2,
            (ay + by) / 2,
            ((ax - bx) as f32).hypot((ay - by) as f32),
        )
    }
    pub fn begin(
        &mut self,
        id: u64,
        x: i32,
        y: i32,
        time: u32,
        scale: f32,
        seek: bool,
    ) -> GestureAction {
        self.last_touch = Some((time, x, y));
        if self.points.iter().any(|p| p.0 == id) {
            return GestureAction::None;
        }
        self.points.push((id, x, y));
        if self.points.len() == 1 {
            self.mode = Some(if seek {
                Mode::Seek
            } else {
                Mode::Single {
                    start: (x, y),
                    moved: false,
                }
            });
            if seek {
                return GestureAction::Seek(x, false);
            }
        } else if self.points.len() == 2 && matches!(self.mode, Some(Mode::Single { .. })) {
            let span = self.pair().2;
            self.mode = Some(Mode::Pinch {
                span: span.max(1.0),
                scale,
                applied: scale,
            });
        } else if !matches!(self.mode, Some(Mode::Seek)) {
            self.mode = Some(Mode::Consumed);
        }
        GestureAction::None
    }
    pub fn update(&mut self, id: u64, x: i32, y: i32, time: u32,
                  stops: &mut ZoomStops, now: Instant) -> GestureAction {
        self.last_touch = Some((time, x, y));
        let Some(i) = self.points.iter().position(|p| p.0 == id) else {
            return GestureAction::None;
        };
        let (_, last_x, last_y) = self.points[i];
        self.points[i] = (id, x, y);
        match self.mode {
            Some(Mode::Seek) if i == 0 => GestureAction::Seek(x, false),
            Some(Mode::Single { start, moved }) => {
                if moved || (x - start.0).abs().max((y - start.1).abs()) > 5 {
                    self.mode = Some(Mode::Single { start, moved: true });
                    GestureAction::Pan(x - last_x, y - last_y)
                } else {
                    GestureAction::None
                }
            }
            Some(Mode::Pinch {
                span,
                scale,
                applied,
            }) if self.points.len() == 2 => {
                let (cx, cy, dist) = self.pair();
                // Consume even sub-step forward motion during a hold. Keep the
                // anchor for a reversal so small successive motions can add up.
                if dist != span && stops.held_direction(applied, now) == Some(dist > span) {
                    self.rebase_pinch(applied);
                    return GestureAction::ZoomHeld;
                }
                let target = scale * dist / span;
                let next = (target * 10.0).round().clamp(1.0, 400.0) / 10.0;
                if (dist - span).abs() >= 3.0
                    && (target - applied).abs() >= 0.06
                    && (target - applied).signum() == (next - applied).signum()
                    && next != applied
                {
                    let actual = stops.limit(applied, next, now);
                    if stops.held_direction(actual, now).is_some() {
                        self.rebase_pinch(actual);
                    } else {
                        self.mode = Some(Mode::Pinch { span, scale, applied: actual });
                    }
                    GestureAction::Zoom(cx, cy, actual)
                } else {
                    GestureAction::None
                }
            }
            _ => GestureAction::None,
        }
    }
    pub fn end(&mut self, id: u64, x: i32, y: i32, time: u32) -> GestureAction {
        self.last_touch = Some((time, x, y));
        let Some(i) = self.points.iter().position(|p| p.0 == id) else {
            return GestureAction::None;
        };
        let action = match self.mode {
            Some(Mode::Seek) if i == 0 => GestureAction::Seek(x, true),
            Some(Mode::Single {
                start,
                moved: false,
            }) if (x - start.0).abs().max((y - start.1).abs()) <= 5 => GestureAction::Tap(x, y),
            _ => GestureAction::None,
        };
        let keep_seek = matches!(self.mode, Some(Mode::Seek)) && i != 0;
        self.points.remove(i);
        if self.points.is_empty() {
            self.mode = None;
        } else if !keep_seek {
            self.mode = Some(Mode::Consumed);
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zoom_feedback_expires_one_second_after_the_last_actual_change() {
        let mut feedback = ZoomFeedback::default();
        let start = Instant::now();
        assert!(!feedback.visible(start));
        assert!(!feedback.changed(1., 1., start));
        assert!(!feedback.changed(1., f32::NAN, start));
        assert!(!feedback.changed(1., 0., start));
        assert!(feedback.changed(1., 1.1, start));
        assert!(feedback.visible(start + Duration::from_millis(999)));
        assert!(!feedback.changed(1.1, 1.1, start + Duration::from_millis(800)));
        assert!(!feedback.visible(start + Duration::from_millis(1000)));
        assert!(feedback.expire(start + Duration::from_millis(1000)));
        assert!(!feedback.expire(start + Duration::from_millis(1001)));
        assert!(feedback.changed(1.1, 1.2, start));
        let latest = start + Duration::from_millis(700);
        assert!(feedback.changed(1.2, 1.3, latest));
        assert!(!feedback.expire(start + Duration::from_millis(1000)));
        assert!(feedback.visible(latest + Duration::from_millis(999)));
        assert!(feedback.expire(latest + Duration::from_millis(1000)));
        feedback.changed(1.3, 1., latest);
        feedback.clear();
        assert!(!feedback.visible(latest));
    }

    #[test]
    fn held_input_refreshes_visibility_without_repainting_unchanged_pixels() {
        let at = Instant::now();
        let mut feedback = ZoomFeedback::default();
        assert!(feedback.changed(0.9, 1., at));
        assert!(!feedback.refresh(at + Duration::from_millis(850)));
        assert!(feedback.visible(at + Duration::from_millis(1849)));
        assert!(feedback.expire(at + Duration::from_millis(1850)));
        assert!(feedback.refresh(at + Duration::from_millis(1900)));
        assert!(!feedback.refresh(at + Duration::from_millis(1901)));
        assert!(feedback.expire(at + Duration::from_millis(2901)));
    }

    #[test]
    fn decimal_file_units_and_fractional_fit() {
        for (bytes, expected) in [(0, "0 B"), (1234, "1.2 kB"), (1_234_567, "1.2 MB"),
                                   (1_234_567_890, "1.23 GB")] {
            assert_eq!(file_size(Some(bytes)), expected);
        }
        assert_eq!(file_size(None), "Size unavailable");
        let image = (1000, 900);
        let normal = DisplayGeometry::at_scale(image, 0.45678);
        assert_eq!(normal.zoom_label(false), "Fit 45.7%");
        assert_eq!(normal.zoom_percent(), "45.7%");
        assert_eq!(DisplayGeometry::at_scale(image, 1.).zoom_percent(), "100%");
        assert_eq!(normal.dimensions(image, 480), "Source 1000×900   ·   Display 457×411 px");
        let manual = DisplayGeometry::at_scale(image, 0.5);
        assert_eq!(file_summary(&manual.zoom_label(true), "PNG", Some(1234), std::path::Path::new("test.png")),
                   "Zoom 50% · PNG · 1.2 kB · test.png");
        let reference = DisplayGeometry::at_scale((240, 480), 306. / 480.);
        assert_eq!(reference.dimensions((360, 240), 240), "360×240 -> 153×306 px · Ref 240×480");
    }

    #[test]
    fn more_stays_at_the_same_position_and_buttons_retain_alpha() {
        let mut c = super::super::Canvas::viewer_overlay(400, 88);
        draw_chrome(&mut c, 200, false);
        let px = |x: usize, y: usize| &c.data[(y * 400 + x)*4..(y * 400 + x)*4+4];
        assert_eq!(px(356, 23), &[0, 0, 0, 128]);
        assert_eq!(px(356, 44), &[251, 248, 243, 255]);
        assert_eq!(px(1, 1), &[0;4]);
        assert!(matches!(chrome_hit(178, 22, 200, false), Some(Chrome::Reveal)));
        assert!(matches!(chrome_hit(178, 22, 200, true), Some(Chrome::Menu)));
        assert!(chrome_hit(80, 60, 200, false).is_none());
    }

    #[test]
    fn wheel_steps_and_fractional_fit() {
        assert_eq!(stepped(0.431, 1), 0.5);
        assert_eq!(stepped(0.431, -1), 0.4);
        assert_eq!(stepped(0.7, -1), 0.6);
        assert_eq!(stepped(0.03, 1), 0.1);
        assert_eq!(stepped(0.03, -1), 0.03);
        assert_eq!(stepped(43.0, 1), 43.0);
    }

    #[test]
    fn whole_scale_stops_have_fixed_deadlines_and_do_not_queue_input() {
        let mut stops = ZoomStops::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut scale = stops.limit(0.625, 3.7, start);
        assert_eq!(scale, 1.);
        for t in [100, 1200, 2200, 2999] {
            scale = stops.limit(scale, 3.7, at(t));
            assert_eq!(scale, 1.);
        }
        // A fresh small step at expiry has no debt from the four large steps.
        scale = stops.step(scale, 1, at(3000));
        assert_eq!(scale, 1.1);
        scale = stops.limit(scale, 3.7, at(3001));
        assert_eq!(scale, 2.);
        assert_eq!(stops.limit(scale, 3.7, at(6000)), 2.);
        assert_eq!(stops.limit(scale, 3.7, at(6001)), 3.);
        // Reversing is immediate, then descending meets each mark in turn.
        assert_eq!(stops.limit(3., 0.2, at(6002)), 2.);
        assert_eq!(stops.limit(2., 0.2, at(9001)), 2.);
        assert_eq!(stops.limit(2., 0.2, at(9002)), 1.);
        assert_eq!(stops.limit(1., 0.2, at(12002)), 0.2);
    }

    #[test]
    fn pinch_consumes_motion_at_a_stop_and_reverses_from_current_span() {
        let mut g = Gesture::default();
        let mut stops = ZoomStops::default();
        let start = Instant::now();
        g.begin(1, 0, 0, 1, 0.8, false);
        g.begin(2, 100, 0, 2, 0.8, false);
        let mut move_to = |x: i32, ms: u32| g.update(2, x, 0, ms, &mut stops,
            start + Duration::from_millis(u64::from(ms)));
        assert_eq!(move_to(300, 10), GestureAction::Zoom(150, 0, 1.));
        assert_eq!(move_to(500, 100), GestureAction::ZoomHeld);
        assert_eq!(move_to(700, 3008), GestureAction::ZoomHeld);
        assert_eq!(move_to(701, 3009), GestureAction::ZoomHeld);
        assert_eq!(move_to(702, 3010), GestureAction::None);
        assert_eq!(move_to(751, 3011), GestureAction::Zoom(375, 0, 1.1));
        assert_eq!(move_to(1390, 3012), GestureAction::Zoom(695, 0, 2.));
        assert_eq!(move_to(1900, 3013), GestureAction::ZoomHeld);
        assert_eq!(move_to(1800, 3014), GestureAction::Zoom(900, 0, 1.9));
    }

    #[test]
    fn pinch_is_stepped_and_never_becomes_a_tap() {
        let mut g = Gesture::default();
        let mut stops = ZoomStops::default();
        let now = Instant::now();
        g.begin(1, 0, 0, 1, 1.0, false);
        g.begin(2, 100, 0, 2, 1.0, false);
        assert_eq!(g.update(2, 107, 0, 3, &mut stops, now), GestureAction::Zoom(53, 0, 1.1));
        assert_eq!(g.update(2, 105, 0, 4, &mut stops, now), GestureAction::None);
        assert_eq!(g.end(2, 105, 0, 5), GestureAction::None);
        assert_eq!(g.end(1, 0, 0, 6), GestureAction::None);
    }
    #[test]
    fn secondary_contact_does_not_take_over_a_seek() {
        let mut g = Gesture::default();
        assert_eq!(
            g.begin(8, 20, 0, 1, 1.0, true),
            GestureAction::Seek(20, false)
        );
        g.begin(9, 33, 0, 2, 1.0, false);
        assert_eq!(g.update(9, 50, 0, 3, &mut ZoomStops::default(), Instant::now()), GestureAction::None);
        assert_eq!(g.end(8, 73, 0, 4), GestureAction::Seek(73, true));
        assert_eq!(g.end(9, 50, 0, 5), GestureAction::None);
    }
}
