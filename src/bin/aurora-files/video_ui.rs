//! Native playback occupies its own child. The seek strip and floating controls
//! are sibling windows, so neither can be covered by a new decoder surface.
use super::media_controls::{self as controls, Chrome, Gesture, GestureAction};
use super::video_backend::{VideoBackend, VideoDetails};
use super::video_surface::VideoOverlay;
use std::sync::Arc;
use x11rb::connection::RequestConnection as _;
use x11rb::protocol::shape::{self, ConnectionExt as _};
use super::*;

const TIMELINE_H: i32 = 58;
const DETAILS_H: i32 = 55;
const MENU_ITEMS: [&str; 4] = [
    "Zoom in   +",
    "Zoom out   -",
    "Fit video",
    "Open in external player",
];
const MENU_W: i32 = 196;
const MENU_ROW: i32 = 44;
const BAR_LEFT: i32 = 53;
const BAR_RIGHT: i32 = 14;
const EXTERNAL_NOTICE: &str = "Install mpv or ffplay for external playback.";

#[derive(Clone, Copy, PartialEq)]
enum Command {
    Ignore,
    Done,
    Close,
    Maximize,
    External,
}

pub(super) struct VideoWindow {
    window: Window,
    surface: Window,
    renderer: super::video_surface::VideoSurface,
    panel: VideoOverlay,
    strip: VideoOverlay,
    zoom_overlay: VideoOverlay,
    zoom_feedback: controls::ZoomFeedback,
    zoom_stops: controls::ZoomStops,
    zoom_dirty: bool,
    input: Window,
    badge: Option<Window>,
    badge_dirty: bool,
    gc: Gcontext,
    width: u16,
    height: u16,
    pixels: (u16, u16),
    path: PathBuf,
    file_size: Option<u64>,
    backend: Option<VideoBackend>,
    details: Option<Arc<VideoDetails>>,
    error: Option<String>,
    audio_warning: Option<String>,
    external_notice_until: Option<Instant>,
    external_geometry: Option<(i32, i32, u16, u16)>,
    controls: bool,
    menu: bool,
    gesture: Gesture,
    press: Option<(i32, i32)>,
    zoom: Option<f32>,
    requested_full_hd: bool,
    dragging: bool,
    displayed_seek: Option<(i64, Instant)>,
    last_progress: Instant,
    time: i64,
    duration: Option<i64>,
    paused: bool,
    panel_dirty: bool,
    strip_dirty: bool,
    layout_dirty: bool,
}

/// Keep the More button clear of the footer on short displays. Use the
/// available rows for the file summary first, then dimensions and streams.
fn footer_positions(height: u16) -> (i32, i32) {
    let height = i32::from(height);
    let top = (height - TIMELINE_H - DETAILS_H).max(controls::CONTROL_H.min(height));
    let available = height - top;
    let details = (available - TIMELINE_H).clamp(18, DETAILS_H).min(available);
    (top, top + details)
}

impl VideoWindow {
    fn create(app: &App, path: &Path) -> AnyResult<Self> {
        let (x, y, width, height) = if app.viewer_only {
            (0, 0, app.width, app.height)
        } else {
            app.media_window_geometry()?
        };
        let conn = &app.conn;
        let window = if app.viewer_only {
            app.window
        } else {
            conn.generate_id()?
        };
        let mask = EventMask::EXPOSURE
            | EventMask::KEY_PRESS
            | EventMask::STRUCTURE_NOTIFY
            | EventMask::FOCUS_CHANGE;
        if !app.viewer_only {
            conn.create_window(
                app.depth,
                window,
                app.root,
                x as i16,
                y as i16,
                width,
                height,
                0,
                WindowClass::INPUT_OUTPUT,
                x11rb::COPY_FROM_PARENT,
                &CreateWindowAux::new()
                    .background_pixel(0x152330)
                    .event_mask(mask),
            )?
            .check()?;
        }
        // On partial construction, destroying the parent also frees every child.
        let build = || -> AnyResult<Self> {
            controls::viewer_hint(&**conn, window)?;
            let title = format!(
                "Aurora Video · {}",
                path.file_name().unwrap_or_default().to_string_lossy()
            );
            conn.change_property8(
                PropMode::REPLACE,
                window,
                AtomEnum::WM_NAME,
                AtomEnum::STRING,
                title.as_bytes(),
            )?;
            let net_name = conn.intern_atom(false, b"_NET_WM_NAME")?.reply()?.atom;
            conn.change_property8(
                PropMode::REPLACE,
                window,
                net_name,
                app.utf8_string_atom,
                title.as_bytes(),
            )?;
            conn.change_property8(
                PropMode::REPLACE,
                window,
                AtomEnum::WM_CLASS,
                AtomEnum::STRING,
                b"aurora-files\0Aurora Files\0",
            )?;
            conn.change_property32(
                PropMode::REPLACE,
                window,
                app.wm_protocols,
                AtomEnum::ATOM,
                &[app.wm_delete],
            )?;
            let child = |input: bool| -> AnyResult<Window> {
                let id = conn.generate_id()?;
                let (depth, class, aux) = if input {
                    (
                        0,
                        WindowClass::INPUT_ONLY,
                        CreateWindowAux::new().event_mask(
                            EventMask::BUTTON_PRESS
                                | EventMask::BUTTON_RELEASE
                                | EventMask::POINTER_MOTION,
                        ),
                    )
                } else {
                    (
                        app.depth,
                        WindowClass::INPUT_OUTPUT,
                        CreateWindowAux::new()
                            .background_pixel(0x152330)
                            .event_mask(EventMask::EXPOSURE),
                    )
                };
                conn.create_window(
                    depth,
                    id,
                    window,
                    0,
                    0,
                    1,
                    1,
                    0,
                    class,
                    x11rb::COPY_FROM_PARENT,
                    &aux,
                )?
                .check()?;
                conn.map_window(id)?;
                Ok(id)
            };
            let surface = child(false)?;
            let strip = child(false)?;
            let panel = child(false)?;
            let badge = if app.viewer_only {
                Some(child(false)?)
            } else {
                None
            };
            // The visual-only HUD covers the startup badge while zooming;
            // the full-window input plane stays above both.
            let zoom_overlay = child(false)?;
            conn.unmap_window(zoom_overlay)?;
            let input = child(true)?;
            controls::select_touch(&**conn, input);
            let gc = conn.generate_id()?;
            conn.create_gc(gc, window, &CreateGCAux::new().graphics_exposures(0))?
                .check()?;
            let pixels = controls::desktop_size(width, height);
            let mut view = Self {
                window,
                surface,
                renderer: super::video_surface::VideoSurface::new(&**conn, surface, gc, app.depth),
                panel: VideoOverlay::new(panel),
                strip: VideoOverlay::new(strip),
                zoom_overlay: VideoOverlay::new(zoom_overlay),
                zoom_feedback: Default::default(),
                zoom_stops: Default::default(),
                zoom_dirty: false,
                input,
                badge,
                badge_dirty: true,
                gc,
                width: controls::ui_len(pixels.0),
                height: controls::ui_len(pixels.1),
                pixels,
                path: path.into(),
                file_size: std::fs::metadata(path).ok().map(|m| m.len()),
                backend: None,
                details: None,
                error: None,
                audio_warning: None,
                external_notice_until: None,
                external_geometry: None,
                controls: true,
                menu: false,
                gesture: Gesture::default(),
                press: None,
                zoom: None,
                requested_full_hd: false,
                dragging: false,
                displayed_seek: None,
                last_progress: Instant::now(),
                time: 0,
                duration: None,
                paused: false,
                panel_dirty: true,
                strip_dirty: true,
                layout_dirty: true,
            };
            view.layout(conn)?;
            conn.map_window(window)?;
            conn.flush()?;
            conn.get_geometry(surface)?.reply()?;
            match VideoBackend::open(path) {
                Ok(player) => view.backend = Some(player),
                Err(error) => view.error = Some(error),
            }
            Ok(view)
        };
        let result = build();
        if result.is_err() && !app.viewer_only {
            let _ = conn.destroy_window(window);
        }
        result
    }
    /// Top of the footer for hit testing. Painting and Fit use the entire window.
    fn media_height(&self) -> i32 {
        if self.controls { footer_positions(self.height).0 }
        else { i32::from(self.height) }
    }

    fn timeline_top(&self) -> i32 { footer_positions(self.height).1 }

    fn picture_pixels(&self) -> (u16, u16) { self.pixels }

    fn seek_hit(&self, x: i32, y: i32) -> bool {
        self.controls && !self.menu && y >= self.timeline_top() && x >= BAR_LEFT - 5
            && controls::chrome_hit(x, y, i32::from(self.width), true).is_none()
    }

    fn menu_row(&self) -> i32 {
        ((i32::from(self.height) - controls::CONTROL_H) / MENU_ITEMS.len() as i32).clamp(1, MENU_ROW)
    }
    fn panel_size(&self) -> (i32, i32) {
        let w = if self.menu {
            MENU_W
        } else if self.controls {
            controls::CONTROL_W
        } else {
            controls::CONTROL_H
        };
        (
            w.min(i32::from(self.width)),
            (controls::CONTROL_H
                + if self.menu {
                    MENU_ITEMS.len() as i32 * self.menu_row()
                } else {
                    0
                })
            .min(i32::from(self.height)),
        )
    }
    fn layout(&mut self, conn: &scale::ScaledConn) -> AnyResult<()> {
        let (w, h) = (i32::from(self.pixels.0), i32::from(self.pixels.1));
        let (pw, ph) = self.panel_size();
        let panel_x = (i32::from(self.width) - pw) * 2;
        let strip_y = (self.media_height() * 2).min(h);
        for (id, x, y, width, height) in [
            (self.surface, 0, 0, w, h),
            (self.panel.window, panel_x, 0, w - panel_x, (ph * 2).min(h)),
            (self.input, 0, 0, w, h),
        ] {
            conn.0.configure_window(id, &ConfigureWindowAux::new()
                .x(x).y(y).width(width.max(1) as u32).height(height.max(1) as u32))?;
        }
        if self.controls {
            conn.0.configure_window(self.strip.window, &ConfigureWindowAux::new().x(0).y(strip_y)
                .width(w as u32).height((h-strip_y).max(1) as u32))?;
            conn.0.map_window(self.strip.window)?;
        } else {
            conn.0.unmap_window(self.strip.window)?;
        }
        let (zx, zy, zw, zh) = controls::zoom_feedback_rect(self.pixels);
        conn.0.configure_window(self.zoom_overlay.window, &ConfigureWindowAux::new()
            .x(zx).y(zy).width(u32::from(zw)).height(u32::from(zh)))?;
        self.zoom_dirty = true;
        self.renderer.invalidate();
        if let Some(badge) = self.badge {
            conn.0.configure_window(badge, &ConfigureWindowAux::new()
                .x((w - 216) / 2).y((h - 88) / 2).width(216).height(88))?;
            self.badge_dirty = true;
        }
        self.layout_dirty = false;
        self.panel_dirty = true;
        self.strip_dirty = true;
        Ok(())
    }
    fn actual_zoom(&self) -> f32 {
        self.details.as_ref().map_or(self.zoom.unwrap_or(1.), |info|
            super::video_surface::display_geometry(self.picture_pixels(), info.presentation, self.zoom).scale())
    }
    fn step_zoom(&mut self, direction: i32) {
        let current = self.actual_zoom();
        let now = Instant::now();
        let next = self.zoom_stops.step(current, direction, now);
        self.gesture.rebase_pinch(next);
        if next != current {
            self.apply_zoom(Some(next));
        } else if self.zoom_stops.held_direction(current, now) == Some(direction > 0) {
            self.zoom_dirty |= self.zoom_feedback.refresh(now);
        }
    }
    fn set_zoom(&mut self, zoom: Option<f32>) {
        self.zoom_stops.clear();
        self.apply_zoom(zoom);
        self.gesture.rebase_pinch(self.actual_zoom());
    }
    fn apply_zoom(&mut self, zoom: Option<f32>) {
        let before = self.actual_zoom();
        self.zoom = zoom;
        let after = self.actual_zoom();
        self.zoom_dirty |= self.zoom_feedback.changed(before, after, Instant::now());
        self.renderer.invalidate();
        self.strip_dirty = true;
    }
    fn seek_target(&self, x: i32) -> Option<i64> {
        self.duration.filter(|&d| d > 0).map(|d| {
            let width = (i32::from(self.width) - BAR_LEFT - BAR_RIGHT).max(1);
            ((f64::from((x - BAR_LEFT).clamp(0, width)) / f64::from(width)) * d as f64).round()
                as i64
        })
    }
    fn seek(&mut self, x: i32, finish: bool) {
        if let Some(target) = self.seek_target(x) {
            self.displayed_seek = Some((target, Instant::now()));
            self.strip_dirty = true;
            if let Some(player) = &mut self.backend {
                if finish { player.seek_ms(target); } else { player.scrub_ms(target); }
            }
        }
        if finish { self.dragging = false; }
    }

    fn cancel_scrub(&mut self) {
        if self.dragging {
            if let Some(player) = &mut self.backend { player.cancel_scrub(); }
            self.displayed_seek = None;
            self.strip_dirty = true;
        }
        self.dragging = false;
    }
    fn tap(&mut self, x: i32, y: i32) -> Command {
        let width = i32::from(self.width);
        let cmd = match controls::chrome_hit(x, y, width, self.controls) {
            Some(Chrome::Close) => return Command::Close,
            Some(Chrome::Maximize) => return Command::Maximize,
            Some(Chrome::Menu) => {
                self.menu = !self.menu;
                Command::Done
            }
            Some(Chrome::Hide | Chrome::Reveal) => {
                self.controls = !self.controls;
                self.menu = false;
                Command::Done
            }
            None if self.menu => {
                let (pw, ph) = self.panel_size();
                self.menu = false;
                if x >= width - pw && (controls::CONTROL_H..ph).contains(&y) {
                    match (y - controls::CONTROL_H) / self.menu_row() {
                        0 => self.step_zoom(1),
                        1 => self.step_zoom(-1),
                        2 => self.set_zoom(None),
                        3 => {
                            self.layout_dirty = true;
                            return Command::External;
                        }
                        _ => {}
                    }
                }
                Command::Done
            }
            None if self.controls && y >= self.media_height() => {
                if y >= self.timeline_top() {
                    if x < BAR_LEFT - 5 {
                        if let Some(b) = &mut self.backend { b.toggle_pause(); }
                        self.strip_dirty = true;
                    } else {
                        self.seek(x, true);
                    }
                }
                return Command::Done;
            }
            None if self.controls => {
                self.controls = false;
                Command::Done
            }
            None => return Command::Done,
        };
        self.layout_dirty = true;
        cmd
    }
    pub(super) fn owns_input_or_window(&self, window: Window) -> bool {
        self.input == window || self.window == window
    }

    pub(super) fn is_top_level(&self, window: Window) -> bool { self.window == window }

    pub(super) fn move_target(&self, input: Window, x: i32, y: i32) -> Option<(Window, bool)> {
        let width = i32::from(self.width);
        (input == self.input).then(|| (self.window, !self.menu && (0..width).contains(&x)
            && (0..self.media_height()).contains(&y)
            && controls::chrome_hit(x, y, width, self.controls).is_none()))
    }

    pub(super) fn cancel_picture_press(&mut self) {
        self.press = None;
        self.gesture.clear();
    }

    fn event(&mut self, app: &App, event: &Event) -> AnyResult<Command> {
        if let Some((window, phase, id, x, y, time)) = controls::touch_sample(event) {
            if window != self.input {
                return Ok(Command::Ignore);
            }
            let action = match phase {
                0 => self.gesture.begin(
                    id,
                    x,
                    y,
                    time,
                    self.actual_zoom(),
                    self.seek_hit(x, y),
                ),
                1 => self.gesture.update(id, x, y, time, &mut self.zoom_stops, Instant::now()),
                _ => self.gesture.end(id, x, y, time),
            };
            let cmd = match action {
                GestureAction::Tap(x, y) => self.tap(x, y),
                GestureAction::Zoom(_, _, scale) => {
                    self.apply_zoom(Some(scale));
                    Command::Done
                }
                GestureAction::ZoomHeld => {
                    self.zoom_dirty |= self.zoom_feedback.refresh(Instant::now());
                    Command::Done
                }
                GestureAction::Seek(x, finish) => {
                    self.dragging = !finish;
                    self.seek(x, finish);
                    Command::Done
                }
                _ => Command::Done,
            };
            return Ok(cmd);
        }
        match event {
            Event::Expose(ev) if self.badge == Some(ev.window) => {
                self.badge_dirty = true;
            }
            Event::Expose(ev)
                if [
                    self.window,
                    self.surface,
                    self.input,
                    self.strip.window,
                    self.panel.window,
                    self.zoom_overlay.window,
                ]
                .contains(&ev.window) =>
            {
                if ev.window == self.surface {
                    self.renderer.invalidate();
                }
                self.panel_dirty |= ev.window == self.panel.window;
                self.strip_dirty |= ev.window == self.strip.window;
                self.zoom_dirty |= ev.window == self.zoom_overlay.window;
            }
            Event::ConfigureNotify(ev) if ev.window == self.window => {
                if (ev.width, ev.height) != self.pixels {
                    self.pixels = (ev.width, ev.height);
                    self.width = controls::ui_len(ev.width);
                    self.height = controls::ui_len(ev.height);
                    self.zoom_stops.clear();
                    self.gesture.rebase_pinch(self.actual_zoom());
                    self.layout_dirty = true;
                }
            }
            Event::ButtonPress(ev) if ev.event == self.input => {
                let (x, y) = (i32::from(ev.event_x), i32::from(ev.event_y));
                if ev.detail == 1 && self.gesture.duplicate(ev.time, x, y) {
                    return Ok(Command::Done);
                }
                match ev.detail {
                    1 if self.seek_hit(x, y) => {
                        self.dragging = true;
                        self.seek(x, false);
                    }
                    1 => self.press = Some((x, y)),
                    4 | 5 if y < self.media_height() => {
                        self.step_zoom(if ev.detail == 4 { 1 } else { -1 })
                    }
                    _ => {}
                }
            }
            Event::MotionNotify(ev) if ev.event == self.input => {
                let (x, y) = (i32::from(ev.event_x), i32::from(ev.event_y));
                if self.gesture.duplicate(ev.time, x, y) {
                    return Ok(Command::Done);
                }
                if self.dragging {
                    self.seek(x, false);
                }
                if self
                    .press
                    .is_some_and(|(sx, sy)| (x - sx).abs().max((y - sy).abs()) > 5)
                {
                    self.press = None;
                }
            }
            Event::ButtonRelease(ev) if ev.event == self.input => {
                let (x, y) = (i32::from(ev.event_x), i32::from(ev.event_y));
                if ev.detail == 1 && !self.gesture.duplicate(ev.time, x, y) {
                    if self.dragging {
                        self.seek(x, true);
                    } else if self
                        .press
                        .take()
                        .is_some_and(|(sx, sy)| (x - sx).abs().max((y - sy).abs()) <= 5)
                    {
                        return Ok(self.tap(x, y));
                    }
                }
            }
            Event::KeyPress(ev) if ev.event == self.window => {
                let keys = app.conn.get_keyboard_mapping(ev.detail, 1)?.reply()?;
                let keysym = keys.keysyms.first().copied().unwrap_or(0);
                match keysym {
                    0xff1b if self.external_geometry.take().is_some() => {
                        if let Some(backend) = &mut self.backend {
                            backend.cancel_external();
                        }
                    }
                    0xff1b => return Ok(Command::Close),
                    0x20 => {
                        if let Some(b) = &mut self.backend {
                            b.toggle_pause();
                        }
                    }
                    0x2b | 0x3d | 0x2d => {
                        self.step_zoom(if keysym == 0x2d { -1 } else { 1 });
                        return Ok(Command::Done);
                    }
                    0x30 => self.set_zoom(None),
                    0x31 => self.set_zoom(Some(1.)),
                    0xff51 | 0xff53 => {
                        let delta = if keys.keysyms[0] == 0xff51 {
                            -5000
                        } else {
                            5000
                        };
                        if let (Some(b), Some(d)) = (&mut self.backend, self.duration) {
                            b.seek_ms((self.time + delta).clamp(0, d));
                        }
                    }
                    _ => {}
                }
                self.strip_dirty = true;
            }
            Event::ClientMessage(ev)
                if ev.window == self.window
                    && ev.type_ == app.wm_protocols
                    && ev.data.as_data32()[0] == app.wm_delete =>
            {
                return Ok(Command::Close);
            }
            Event::DestroyNotify(ev) if ev.window == self.window => return Ok(Command::Close),
            Event::FocusOut(ev) if ev.event == self.window => {
                self.gesture.clear();
                self.press = None;
                self.cancel_scrub();
            }
            Event::UnmapNotify(ev) if ev.window == self.window => {
                self.gesture.clear();
                self.press = None;
                self.cancel_scrub();
            }
            _ => return Ok(Command::Ignore),
        }
        Ok(Command::Done)
    }
    fn external_unavailable(&mut self) {
        self.external_notice_until = Some(Instant::now() + Duration::from_secs(5));
        self.strip_dirty = true;
    }

    fn poll(&mut self, app: &App) -> AnyResult<()> {
        let now = Instant::now();
        let zoom_expired = self.zoom_feedback.expire(now);
        if zoom_expired {
            app.conn.0.unmap_window(self.zoom_overlay.window)?;
            // Repaint the retained frame even when playback is paused.
            self.renderer.invalidate();
        }
        if self
            .external_notice_until
            .is_some_and(|until| Instant::now() >= until)
        {
            self.external_notice_until = None;
            self.strip_dirty = true;
        }
        if self.layout_dirty {
            self.layout(&app.conn)?;
        }
        let view = self.picture_pixels();
        let mut painted = false;
        if self.details.is_none() {
            self.details = self.backend.as_ref().and_then(VideoBackend::details);
            if self.details.is_some() {
                self.strip_dirty = true;
                self.zoom_dirty = true;
                if self.zoom.is_none() {
                    self.zoom_stops.clear();
                    self.gesture.rebase_pinch(self.actual_zoom());
                }
            }
        }
        if let Some(player) = &mut self.backend {
            let original = self.details.as_ref().map(|d| d.presentation);
            let frame = player.take_frame();
            let physical_zoom = self.zoom;
            if !self.requested_full_hd
                && original.is_some_and(|size| {
                    super::video_surface::needs_full_hd(view, size, physical_zoom)
                })
            {
                player.request_full_hd();
                self.requested_full_hd = true;
            }
            match self
                .renderer
                .update(&*app.conn, frame, view, original, physical_zoom)
            {
                Ok(changed) => painted = changed,
                Err(err) => {
                    self.error = Some(format!("Cannot display video: {err}"));
                    self.strip_dirty = true;
                    self.backend.take();
                }
            }
        }
        let interval = if self.paused && !self.dragging && self.displayed_seek.is_none() {
            Duration::from_millis(350)
        } else {
            Duration::from_millis(110)
        };
        if self.last_progress.elapsed() >= interval {
            self.last_progress = Instant::now();
            if let Some(player) = &self.backend {
                let time = player.time_ms();
                let duration = player.duration_ms();
                let paused = player.paused();
                self.strip_dirty |=
                    (time / 100, duration, paused) != (self.time / 100, self.duration, self.paused);
                self.time = time.max(0);
                self.duration = duration;
                self.paused = paused;
                let audio_warning = player.audio_warning();
                if self.audio_warning != audio_warning {
                    self.audio_warning = audio_warning;
                    self.strip_dirty = true;
                }
                if player.failed() && self.error.is_none() {
                    self.error = player.error().or_else(|| {
                        Some("Cannot play this video. Use the external player in the menu.".into())
                    });
                    self.strip_dirty = true;
                }
            }
            if self.displayed_seek.is_some_and(|(t, since)| {
                !self.dragging
                    && ((self.time - t).abs() < 400 || since.elapsed() > Duration::from_millis(800))
            }) {
                self.displayed_seek = None;
                self.strip_dirty = true;
            }
        }
        let changed = painted
            || self.panel_dirty
            || self.strip_dirty
            || self.badge_dirty
            || self.zoom_dirty
            || zoom_expired
            || (self.badge.is_some() && app.startup_until.is_none());
        if let Some(id) = self.badge {
            if app.startup_until.is_none() {
                app.conn.destroy_window(id)?;
                self.badge = None;
            } else if self.badge_dirty {
                let mut c = Canvas::viewer(216, 88, Color::rgb(32, 53, 69));
                c.draw_text_center(
                    &app.bold,
                    concat!("v", env!("CARGO_PKG_VERSION")),
                    54,
                    11,
                    18.0,
                    Color::rgb(255, 255, 255),
                );
                self.put(app, &c, id)?;
            }
        }
        self.badge_dirty = false;
        let (panel_w, panel_h) = self.panel_size();
        let panel_x = (i32::from(self.width) - panel_w) * 2;
        let panel_update = if self.panel_dirty {
            let (w, h) = (panel_w, panel_h);
            let mut c = Canvas::viewer_overlay((i32::from(self.pixels.0) - panel_x) as u16,
                                               controls::physical_len(h).min(self.pixels.1));
            controls::draw_chrome(&mut c, w, self.controls);
            if self.menu {
                c.draw_rect(0, controls::CONTROL_H, w, h - controls::CONTROL_H, controls::OVERLAY);
                for (i, text) in MENU_ITEMS.iter().enumerate() {
                    c.draw_text(
                        &app.regular,
                        text,
                        13,
                        controls::CONTROL_H + i as i32 * self.menu_row() + ((self.menu_row() - 16) / 2).max(0),
                        14.0,
                        Color::rgb(242, 247, 250),
                    );
                }
            }
            Some(c)
        } else { None };
        if painted || panel_update.is_some() {
            self.renderer.paint_overlay(&app.conn, &mut self.panel, (panel_x, 0), panel_update)?;
        }
        self.panel_dirty = false;
        let strip_y = (self.media_height() * 2).min(i32::from(self.pixels.1));
        let strip_update = if self.strip_dirty && self.controls {
            let w = i32::from(self.width);
            let h = self.pixels.1.saturating_sub(strip_y as u16).max(1);
            let mut c = Canvas::viewer_overlay(self.pixels.0, h);
            c.draw_rect(0, 0, w, i32::from(c.height), controls::OVERLAY);
            let fg = Color::rgb(241, 247, 251);
            let accent = Color::rgb(124, 225, 206);
            let pos = self.displayed_seek.map(|(p, _)| p).unwrap_or(self.time);
            let time = |ms: i64| format!("{}:{:02}", ms.max(0) / 60000, ms.max(0) / 1000 % 60);
            let timeline = self.timeline_top() - self.media_height();
            if let Some(info) = &self.details {
                let geometry = super::video_surface::display_geometry(view, info.presentation, self.zoom);
                let summary = controls::file_summary(&geometry.zoom_label(self.zoom.is_some()), &info.format, info.file_size.or(self.file_size), &self.path);
                controls::draw_detail(&mut c, &app.regular, &summary, 10, 2, fg);
                let detail = Color::rgb(239, 242, 244);
                if timeline >= 32 {
                    controls::draw_detail(&mut c, &app.regular, &geometry.dimensions(info.encoded, self.width), 10, 19, detail);
                }
                if timeline >= 50 {
                    let compact = self.width < controls::COMPACT_DETAILS_WIDTH;
                    let audio = info.audio.as_ref().map(|s| s.label(compact)).unwrap_or_else(|| "none".into());
                    let streams = format!("Video {}   Audio {audio}", info.video.label(compact));
                    controls::draw_detail(&mut c, &app.regular, &streams, 10, 36, detail);
                }
            } else {
                let format = if self.error.is_some() { "Unknown format" } else { "Reading format…" };
                let summary = controls::file_summary("Fit", format, self.file_size, &self.path);
                controls::draw_detail(&mut c, &app.regular, &summary, 10, 2, fg);
            }
            let transport_h = i32::from(c.height) - timeline;
            let center_y = timeline + (transport_h / 2).min(28);
            let track_y = timeline + (transport_h - 8).clamp(0, 38);
            c.draw_rect(0, timeline, w, 1, Color::rgb(57, 76, 91));
            if self.paused {
                c.draw_line(18, center_y - 9, 30, center_y, 3, fg);
                c.draw_line(30, center_y, 18, center_y + 9, 3, fg);
                c.draw_line(18, center_y - 9, 18, center_y + 9, 3, fg);
            } else {
                c.draw_rect(17, center_y - 8, 4, 17, fg);
                c.draw_rect(26, center_y - 8, 4, 17, fg);
            }
            let label = self
                .error
                .as_deref()
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    format!(
                        "{}  /  {}",
                        time(pos),
                        self.duration.map(time).unwrap_or_else(|| "--".into())
                    )
                });
            let label = if self.external_notice_until.is_some() {
                EXTERNAL_NOTICE.into()
            } else if let Some(warning) = &self.audio_warning {
                format!("{label}   ·   {warning}")
            } else {
                label
            };
            controls::draw_detail(&mut c, &app.regular, &label, BAR_LEFT, timeline + if transport_h >= 44 { 5 } else { 0 }, fg);
            let length = (w - BAR_LEFT - BAR_RIGHT).max(1);
            let percent = self
                .duration
                .filter(|&d| d > 0)
                .map(|d| (pos as f64 / d as f64).clamp(0.0, 1.0))
                .unwrap_or(0.0);
            let progress = (percent * f64::from(length)).round() as i32;
            c.draw_round_rect(BAR_LEFT, track_y - 3, length, 6, 3, Color::rgb(98, 121, 135));
            if progress > 0 {
                c.draw_round_rect(BAR_LEFT, track_y - 3, progress, 6, 3, accent);
            }
            c.draw_circle(
                BAR_LEFT + progress,
                track_y,
                if self.dragging { 8 } else { 6 },
                accent,
            );
            Some(c)
        } else { None };
        if self.controls && (painted || strip_update.is_some()) {
            self.renderer.paint_overlay(&app.conn, &mut self.strip, (0, strip_y), strip_update)?;
        }
        self.strip_dirty = false;
        if self.zoom_feedback.visible(now) {
            let (x, y, w, h) = controls::zoom_feedback_rect(self.pixels);
            let update = if self.zoom_dirty {
                let geometry = self.details.as_ref().map(|info| {
                    super::video_surface::display_geometry(view, info.presentation, self.zoom)
                }).unwrap_or_else(|| controls::DisplayGeometry::at_scale(
                    (1, 1), f64::from(self.actual_zoom())));
                let mut c = Canvas::viewer_overlay(w, h);
                controls::draw_zoom_feedback(&mut c, &app.bold, &geometry);
                if app.conn.0.extension_information(shape::X11_EXTENSION_NAME)?.is_some() {
                    // The overlay compositor samples the video beneath its whole
                    // child window. Clip transparent corners out of that child so
                    // any underlying information strip remains visible there.
                    let mut rects: Vec<Rectangle> = Vec::with_capacity(usize::from(c.ph));
                    for (y, row) in c.data.chunks_exact(usize::from(c.pw) * 4).enumerate() {
                        let mut pixels = row.chunks_exact(4);
                        let Some(left) = pixels.position(|pixel| pixel[3] != 0) else { continue; };
                        let right = left + 1 + pixels.rposition(|pixel| pixel[3] != 0)
                            .map_or(0, |index| index + 1);
                        let width = (right - left) as u16;
                        if let Some(last) = rects.last_mut().filter(|last|
                            last.x == left as i16 && last.width == width
                            && i32::from(last.y) + i32::from(last.height) == y as i32) {
                            last.height += 1;
                        } else {
                            rects.push(Rectangle { x: left as i16, y: y as i16,
                                width, height: 1 });
                        }
                    }
                    app.conn.0.shape_rectangles(shape::SO::SET, shape::SK::BOUNDING,
                        ClipOrdering::YX_BANDED, self.zoom_overlay.window, 0, 0, &rects)?;
                }
                Some(c)
            } else { None };
            if self.zoom_dirty { app.conn.0.map_window(self.zoom_overlay.window)?; }
            if painted || update.is_some() {
                self.renderer.paint_overlay(&app.conn, &mut self.zoom_overlay, (x, y), update)?;
            }
        }
        self.zoom_dirty = false;
        if changed {
            app.conn.flush()?;
        }
        Ok(())
    }
    fn put(&self, app: &App, c: &Canvas, id: Window) -> AnyResult<()> {
        Image::new(
            c.pw,
            c.ph,
            ScanlinePad::Pad32,
            app.depth,
            BitsPerPixel::B32,
            ImageOrder::LsbFirst,
            Cow::Borrowed(&c.data),
        )?
        .put(&*app.conn, id, self.gc, 0, 0)?;
        Ok(())
    }
}

impl App {
    pub(super) fn open_video_window(&mut self, path: &Path) -> AnyResult<()> {
        self.close_video_window();
        self.media_player.take();
        let video = VideoWindow::create(self, path)?;
        self.present_viewer_on_current_workspace(video.window, false);
        self.status = video
            .error
            .clone()
            .unwrap_or_else(|| "Video opened beside Files".into());
        self.video_win = Some(video);
        Ok(())
    }
    pub(super) fn close_video_window(&mut self) {
        if let Some(mut view) = self.video_win.take() {
            drop(view.backend.take());
            view.panel.release(&self.conn);
            view.strip.release(&self.conn);
            view.zoom_overlay.release(&self.conn);
            view.renderer.release(&*self.conn);
            if view.window != self.window {
                let _ = self.conn.destroy_window(view.window);
            } else {
                for id in [
                    Some(view.input),
                    view.badge,
                    Some(view.zoom_overlay.window),
                    Some(view.panel.window),
                    Some(view.strip.window),
                    Some(view.surface),
                ]
                .into_iter()
                .flatten()
                {
                    let _ = self.conn.destroy_window(id);
                }
            }
            let _ = self.conn.free_gc(view.gc);
            let _ = self.conn.flush();
        }
    }
    pub(super) fn handle_video_event(&mut self, event: &Event) -> AnyResult<bool> {
        let Some(mut view) = self.video_win.take() else {
            return Ok(false);
        };
        let command = view.event(self, event);
        let window = view.window;
        self.video_win = Some(view);
        match command? {
            Command::Ignore => Ok(false),
            Command::Done => Ok(true),
            Command::Close => {
                self.close_video_window();
                if self.viewer_only {
                    self.picker_done = true;
                }
                Ok(true)
            }
            Command::Maximize => {
                controls::maximize(&*self.conn, self.root, window)?;
                Ok(true)
            }
            Command::External => {
                let geometry = self.media_window_geometry()?;
                let view = self.video_win.as_mut().unwrap();
                if view.external_geometry.is_some() {
                    return Ok(true);
                }
                if command_exists("mpv") || command_exists("ffplay") {
                    if let Some(backend) = &mut view.backend {
                        backend.hold_for_external();
                    }
                    view.external_geometry = Some(geometry);
                } else {
                    // The FFmpeg-only installation can continue without interrupting its decoder.
                    view.external_unavailable();
                }
                Ok(true)
            }
        }
    }
    pub(super) fn poll_video(&mut self) -> AnyResult<()> {
        let Some(mut view) = self.video_win.take() else {
            return Ok(());
        };
        if let Some(geometry) = view.external_geometry.filter(|_| {
            view.backend
                .as_ref()
                .is_none_or(VideoBackend::external_ready)
        }) {
            view.external_geometry = None;
            let player =
                MediaView::open_player_window(&view.path, FileKind::Video, geometry, &self.display);
            if player.player.is_some() {
                self.video_win = Some(view);
                self.close_video_window();
                if self.viewer_only {
                    self.conn.unmap_window(self.window)?;
                }
                self.media_player = Some(player);
                return Ok(());
            }
            if let Some(backend) = &mut view.backend {
                backend.cancel_external();
            }
            view.external_unavailable();
        }
        let result = view.poll(self);
        self.video_win = Some(view);
        result
    }
}
impl Drop for App {
    fn drop(&mut self) {
        self.close_video_window();
    }
}


#[cfg(test)]
mod overlay_tests {
    use super::*;
    #[test]
    fn video_stop_uses_the_presentation_scale_reported_in_the_footer() {
        let view = (190, 160);
        let reference = (200, 80);
        let geometry = |zoom| crate::video_surface::display_geometry(view, reference, zoom);
        let mut stops = controls::ZoomStops::default();
        let at = Instant::now();
        let fit = geometry(None);
        assert_eq!(fit.zoom_label(false), "Fit 95%");
        let scale = stops.step(fit.scale(), 1, at);
        let stopped = geometry(Some(scale));
        assert_eq!(stopped.size, (200, 80));
        assert_eq!(stopped.zoom_label(true), "Zoom 100%");
        assert_eq!(stops.step(stopped.scale(), 1, at + Duration::from_millis(2999)), 1.);
        let next = stops.step(stopped.scale(), 1, at + Duration::from_secs(3));
        assert_eq!(geometry(Some(next)).size, (220, 88));
    }

    #[test]
    fn footer_preserves_more_and_seek_targets_on_short_windows() {
        assert_eq!(footer_positions(250), (137, 192));
        assert_eq!(footer_positions(125), (44, 67));
        assert_eq!(footer_positions(90), (44, 62));
        assert_eq!(footer_positions(35), (35, 35));
    }
}
