//! Native playback occupies its own child. The seek strip and floating controls
//! are sibling windows, so neither can be covered by a new decoder surface.
use super::media_controls::{self as controls, Chrome, Gesture, GestureAction};
use super::video_backend::VideoBackend;
use super::*;

const STRIP: i32 = 58;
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
    panel: Window,
    strip: Window,
    input: Window,
    badge: Option<Window>,
    badge_dirty: bool,
    gc: Gcontext,
    width: u16,
    height: u16,
    path: PathBuf,
    backend: Option<VideoBackend>,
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
    pending_seek: Option<i64>,
    last_seek: Option<Instant>,
    displayed_seek: Option<(i64, Instant)>,
    last_progress: Instant,
    time: i64,
    duration: Option<i64>,
    paused: bool,
    panel_dirty: bool,
    strip_dirty: bool,
    layout_dirty: bool,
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
            let input = child(true)?;
            controls::select_touch(&**conn, input);
            let gc = conn.generate_id()?;
            conn.create_gc(gc, window, &CreateGCAux::new().graphics_exposures(0))?
                .check()?;
            let mut view = Self {
                window,
                surface,
                renderer: super::video_surface::VideoSurface::new(&**conn, surface, gc, app.depth),
                panel,
                strip,
                input,
                badge,
                badge_dirty: true,
                gc,
                width,
                height,
                path: path.into(),
                backend: None,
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
                pending_seek: None,
                last_seek: None,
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
    fn media_height(&self) -> i32 {
        (i32::from(self.height) - STRIP).max(1)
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
                    MENU_ITEMS.len() as i32 * MENU_ROW
                } else {
                    0
                })
            .min(self.media_height()),
        )
    }
    fn layout(&mut self, conn: &scale::ScaledConn) -> AnyResult<()> {
        let w = i32::from(self.width);
        let h = i32::from(self.height);
        let video_h = self.media_height();
        let (pw, ph) = self.panel_size();
        for (id, x, y, width, height) in [
            (self.surface, 0, 0, w, video_h),
            (self.strip, 0, video_h, w, h - video_h),
            (self.panel, w - pw, 0, pw, ph),
            (self.input, 0, 0, w, h),
        ] {
            conn.configure_window(
                id,
                &ConfigureWindowAux::new()
                    .x(x)
                    .y(y)
                    .width(width.max(1) as u32)
                    .height(height.max(1) as u32),
            )?;
        }
        if let Some(badge) = self.badge {
            conn.configure_window(
                badge,
                &ConfigureWindowAux::new()
                    .x((w - 108) / 2)
                    .y((h - 44) / 2)
                    .width(108)
                    .height(44),
            )?;
            self.badge_dirty = true;
        }
        self.layout_dirty = false;
        self.panel_dirty = true;
        self.strip_dirty = true;
        Ok(())
    }
    fn actual_zoom(&self) -> f32 {
        self.zoom.unwrap_or_else(|| {
            self.backend
                .as_ref()
                .and_then(|b| b.size())
                .map(|(w, h)| {
                    (f32::from(self.width) / w.max(1) as f32)
                        .min(self.media_height() as f32 / h.max(1) as f32)
                })
                .unwrap_or(1.0)
        })
    }
    fn step_zoom(&mut self, direction: i32) {
        let current = self.actual_zoom();
        let next = controls::stepped(current, direction);
        if next != current {
            self.set_zoom(Some(next));
        }
    }
    fn set_zoom(&mut self, zoom: Option<f32>) {
        self.zoom = zoom;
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
        if let Some(t) = self.seek_target(x) {
            self.pending_seek = Some(t);
            self.displayed_seek = Some((t, Instant::now()));
            self.strip_dirty = true;
            self.flush_seek(finish);
        }
        if finish {
            self.dragging = false;
        }
    }
    fn flush_seek(&mut self, force: bool) {
        if !force
            && self
                .last_seek
                .is_some_and(|last| last.elapsed() < Duration::from_millis(65))
        {
            return;
        }
        if let (Some(b), Some(target)) = (&mut self.backend, self.pending_seek.take()) {
            b.seek_ms(target);
            self.last_seek = Some(Instant::now());
        }
    }
    fn tap(&mut self, x: i32, y: i32) -> Command {
        let width = i32::from(self.width);
        if y >= self.media_height() {
            if x < BAR_LEFT - 5 {
                if let Some(b) = &mut self.backend {
                    b.toggle_pause();
                }
                self.strip_dirty = true;
            } else {
                self.seek(x, true);
            }
            return Command::Done;
        }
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
                    match (y - controls::CONTROL_H) / MENU_ROW {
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
            None => {
                self.controls = !self.controls;
                Command::Done
            }
        };
        self.layout_dirty = true;
        cmd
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
                    y >= self.media_height() && x >= BAR_LEFT - 5,
                ),
                1 => self.gesture.update(id, x, y, time),
                _ => self.gesture.end(id, x, y, time),
            };
            let cmd = match action {
                GestureAction::Tap(x, y) => self.tap(x, y),
                GestureAction::Zoom(_, _, scale) => {
                    self.set_zoom(Some(scale));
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
                    self.strip,
                    self.panel,
                ]
                .contains(&ev.window) =>
            {
                if ev.window == self.surface {
                    self.renderer.invalidate();
                }
                self.panel_dirty |= ev.window == self.panel;
                self.strip_dirty |= ev.window == self.strip;
            }
            Event::ConfigureNotify(ev) if ev.window == self.window => {
                if (ev.width, ev.height) != (self.width, self.height) {
                    self.width = ev.width;
                    self.height = ev.height;
                    self.layout_dirty = true;
                }
            }
            Event::ButtonPress(ev) if ev.event == self.input => {
                let (x, y) = (i32::from(ev.event_x), i32::from(ev.event_y));
                if ev.detail == 1 && self.gesture.duplicate(ev.time, x, y) {
                    return Ok(Command::Done);
                }
                match ev.detail {
                    1 if y >= self.media_height() && x >= BAR_LEFT - 5 => {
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
                match keys.keysyms.first().copied().unwrap_or(0) {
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
                    0x2b | 0x3d => self.step_zoom(1),
                    0x2d => self.step_zoom(-1),
                    0x30 => self.set_zoom(None),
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
                self.dragging = false;
                self.flush_seek(true);
            }
            Event::UnmapNotify(ev) if ev.window == self.window => {
                self.gesture.clear();
                self.press = None;
                self.dragging = false;
                self.flush_seek(true);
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
        if self
            .external_notice_until
            .is_some_and(|until| Instant::now() >= until)
        {
            self.external_notice_until = None;
            self.strip_dirty = true;
        }
        self.flush_seek(false);
        if self.layout_dirty {
            self.layout(&app.conn)?;
        }
        let view = (
            scale::px_len(u32::from(self.width)).min(u32::from(u16::MAX)) as u16,
            scale::px_len(self.media_height() as u32).min(u32::from(u16::MAX)) as u16,
        );
        let mut painted = false;
        if let Some(player) = &mut self.backend {
            let original = player.size();
            let frame = player.take_frame();
            let physical_zoom = self.zoom.map(|z| z * scale::ui_scale());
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
            || (self.badge.is_some() && app.startup_until.is_none());
        if let Some(id) = self.badge {
            if app.startup_until.is_none() {
                app.conn.destroy_window(id)?;
                self.badge = None;
            } else if self.badge_dirty {
                let mut c = Canvas::new(108, 44, Color::rgb(32, 53, 69));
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
        if self.panel_dirty {
            let (w, h) = self.panel_size();
            let mut c = Canvas::new(w.max(1) as u16, h.max(1) as u16, Color::rgb(21, 35, 48));
            controls::draw_chrome(&mut c, w, self.controls);
            if self.menu {
                for (i, text) in MENU_ITEMS.iter().enumerate() {
                    c.draw_text(
                        &app.regular,
                        text,
                        13,
                        controls::CONTROL_H + i as i32 * MENU_ROW + 8,
                        14.0,
                        Color::rgb(242, 247, 250),
                    );
                }
            }
            self.put(app, &c, self.panel)?;
            self.panel_dirty = false;
        }
        if self.strip_dirty {
            let w = i32::from(self.width);
            let h = (i32::from(self.height) - self.media_height()).max(1);
            let mut c = Canvas::new(self.width, h as u16, Color::rgb(27, 43, 58));
            let fg = Color::rgb(241, 247, 251);
            let accent = Color::rgb(124, 225, 206);
            let pos = self.displayed_seek.map(|(p, _)| p).unwrap_or(self.time);
            let time = |ms: i64| format!("{}:{:02}", ms.max(0) / 60000, ms.max(0) / 1000 % 60);
            if self.paused {
                c.draw_line(18, 19, 30, 28, 3, fg);
                c.draw_line(30, 28, 18, 37, 3, fg);
                c.draw_line(18, 19, 18, 37, 3, fg);
            } else {
                c.draw_rect(17, 20, 4, 17, fg);
                c.draw_rect(26, 20, 4, 17, fg);
            }
            let mode = self
                .zoom
                .map(|z| format!("{}%", (z * 100.0).round() as i32))
                .unwrap_or_else(|| "Fit".into());
            let label = self
                .error
                .as_deref()
                .map(|e| compact(e, ((w - 74) / 7).max(4) as usize))
                .unwrap_or_else(|| {
                    format!(
                        "{}  /  {}    ·    {mode}",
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
            c.draw_text(
                &app.regular,
                &compact(&label, ((w - BAR_LEFT - 6) / 7).max(4) as usize),
                BAR_LEFT,
                5,
                12.0,
                fg,
            );
            let length = (w - BAR_LEFT - BAR_RIGHT).max(1);
            let percent = self
                .duration
                .filter(|&d| d > 0)
                .map(|d| (pos as f64 / d as f64).clamp(0.0, 1.0))
                .unwrap_or(0.0);
            let progress = (percent * f64::from(length)).round() as i32;
            c.draw_round_rect(BAR_LEFT, 35, length, 6, 3, Color::rgb(98, 121, 135));
            if progress > 0 {
                c.draw_round_rect(BAR_LEFT, 35, progress, 6, 3, accent);
            }
            c.draw_circle(
                BAR_LEFT + progress,
                38,
                if self.dragging { 8 } else { 6 },
                accent,
            );
            self.put(app, &c, self.strip)?;
            self.strip_dirty = false;
        }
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
            view.renderer.release(&*self.conn);
            if view.window != self.window {
                let _ = self.conn.destroy_window(view.window);
            } else {
                for id in [
                    Some(view.input),
                    view.badge,
                    Some(view.panel),
                    Some(view.strip),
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
