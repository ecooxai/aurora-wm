use crate::{model::Aurora, canvas::{Canvas, Color, measure_text}, wm_extras::format_shortcut, AnyResult, INK, MUTED, MINT_DARK};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::{shape, xproto::*};

const STARTUP_VERSION: &str = concat!("Aurora WM v", env!("CARGO_PKG_VERSION"));
const BADGE_HEIGHT: u16 = 44;
const BADGE_TEXT_SIZE: f32 = 18.0;
use x11rb::wrapper::ConnectionExt as _;

#[derive(Default)]
pub(crate) struct FullscreenGesture {
    client: Option<Window>,
    edge_at: Option<Instant>,
    pub(crate) visible_until: Option<Instant>,
}

impl FullscreenGesture {
    fn observe(&mut self, client: Option<Window>, y: Option<i32>, now: Instant) -> bool {
        if self.client != client {
            *self = Self { client, ..Self::default() };
        }
        if client.is_none() { return false; }
        if let Some(until) = self.visible_until {
            if now < until { return false; }
            self.visible_until = None;
            self.edge_at = None;
            return true;
        }
        if self.edge_at.is_some_and(|start| now.duration_since(start) > Duration::from_secs(2)) {
            self.edge_at = None;
        }
        if let Some(y) = y {
            if (0..=12).contains(&y) {
                self.edge_at = Some(now);
            } else if y >= 100 && self.edge_at.take().is_some() {
                self.visible_until = Some(now + Duration::from_secs(10));
                return true;
            }
        }
        false
    }
}

impl Aurora {
    pub(crate) fn front_fullscreen(&self) -> Option<(Window, Window)> {
        if self.builtin_window_is_front() || self.screen_asleep { return None; }
        let client = self.active_client?;
        let info = self.clients.get(&client)?;
        (info.fullscreen && info.mapped && self.client_on_active_workspace(info)).then_some((client, info.frame))
    }

    pub(crate) fn topbar_revealed(&self) -> bool {
        self.front_fullscreen().is_none_or(|(client, _)| {
            self.screenshot_mode || self.fullscreen_gesture.client == Some(client)
                && self.fullscreen_gesture.visible_until.is_some_and(|end| end > Instant::now())
        })
    }

    pub(crate) fn observe_fullscreen_pointer(&mut self, logical_y: Option<i16>) -> AnyResult<bool> {
        let client = self.front_fullscreen().map(|(client, _)| client);
        let physical_y = logical_y.map(|y| crate::scale::px(i32::from(y)));
        if self.fullscreen_gesture.observe(client, physical_y, Instant::now()) {
            self.hide_tooltip()?;
            self.raise_chrome()?;
            return Ok(true);
        }
        Ok(false)
    }

    fn badge_size(&self) -> (u16, u16) {
        let width = (measure_text(&self.bold, STARTUP_VERSION, BADGE_TEXT_SIZE) + 32) as u16;
        (width.min(self.screen_width.max(1)), BADGE_HEIGHT.min(self.screen_height.max(1)))
    }

    pub(crate) fn position_startup_badge(&self) -> AnyResult<()> {
        let (w, h) = self.badge_size();
        self.conn.configure_window(self.ui.startup_badge, &ConfigureWindowAux::new()
            .x(i32::from(self.screen_width.saturating_sub(w)) / 2)
            .y(i32::from(self.screen_height.saturating_sub(h)) / 2)
            .width(u32::from(w)).height(u32::from(h)).stack_mode(StackMode::ABOVE))?;
        let outline = crate::draw_helpers::rounded_rect_shape_rects(0, 0, w, h, 12);
        self.conn.shape_rectangles(shape::SO::SET, shape::SK::BOUNDING,
            ClipOrdering::YX_BANDED, self.ui.startup_badge, 0, 0, &outline)?;
        Ok(())
    }

    fn draw_badge(&self, canvas: &mut Canvas, x: i32, y: i32) {
        let (w, h) = self.badge_size();
        canvas.draw_round_rect(x, y, i32::from(w), i32::from(h), 12, Color::rgb(24, 39, 51));
        canvas.draw_text_center(&self.bold, STARTUP_VERSION, x + i32::from(w) / 2,
            y + (i32::from(h) - BADGE_TEXT_SIZE as i32) / 2, BADGE_TEXT_SIZE, Color::rgb(255, 255, 255));
    }

    pub(crate) fn redraw_startup_badge(&self) -> AnyResult<()> {
        let (w, h) = self.badge_size();
        let mut c = Canvas::new(w, h, Color::rgb(24, 39, 51));
        self.draw_badge(&mut c, 0, 0);
        self.upload_canvas(self.ui.startup_badge, &c)
    }

    pub(crate) fn show_startup_badge(&mut self) -> AnyResult<()> {
        self.startup_badge_until = Some(Instant::now() + Duration::from_secs(3));
        if self.shape_supported {
            let win = self.ui.startup_badge;
            self.position_startup_badge()?;
            self.conn.shape_rectangles(shape::SO::SET, shape::SK::INPUT,
                ClipOrdering::YX_BANDED, win, 0, 0, &[])?;
            self.conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_NAME,
                AtomEnum::STRING, STARTUP_VERSION.as_bytes())?;
            self.conn.map_window(win)?;
            self.redraw_startup_badge()?;
            if self.screen_asleep { self.raise_sleep_cover(); }
        } else {
            // Without input shapes, paint inside the existing welcome card.
            self.redraw_welcome()?;
        }
        self.conn.flush()?;
        Ok(())
    }

    fn welcome_geometry(&self) -> (i32, i32, u16, u16) {
        let width = self.screen_width.saturating_sub(16).clamp(1, 442);
        let height = if width < 360 { 345 } else { 305 } + crate::scale::text_extra() as u16 * 6;
        let height = height.min(self.screen_height.saturating_sub(12).max(1));
        (i32::from(self.screen_width - width) / 2, i32::from(self.screen_height - height) / 2, width, height)
    }

    pub(crate) fn show_welcome(&mut self) -> AnyResult<()> {
        let (x, y, w, h) = self.welcome_geometry();
        self.conn.configure_window(self.ui.welcome, &ConfigureWindowAux::new().x(x).y(y)
            .width(u32::from(w)).height(u32::from(h)).stack_mode(StackMode::ABOVE))?;
        self.conn.change_property8(PropMode::REPLACE, self.ui.welcome, AtomEnum::WM_NAME, AtomEnum::STRING, b"Welcome to Aurora")?;
        self.welcome_visible = true;
        self.conn.map_window(self.ui.welcome)?;
        self.redraw_welcome()?;
        if self.screen_asleep { self.raise_sleep_cover(); }
        Ok(())
    }

    pub(crate) fn redraw_welcome(&self) -> AnyResult<()> {
        let (_, _, w, h) = self.welcome_geometry();
        let mut c = Canvas::new(w, h, Color::rgb(248, 252, 253));
        c.draw_rect(0, 0, i32::from(w), 4, MINT_DARK);
        c.draw_text(&self.bold, "Welcome to Aurora", 20, 15, 23.0, INK);
        let shortcut = format_shortcut(self.settings.shortcuts.screenshot);
        let screenshot = if self.settings.topbar_icons.screenshot {
            format!("Use {shortcut} and drag an area, or hold the top-bar camera for 2 seconds to capture the whole screen.")
        } else {
            format!("Use {shortcut} and drag an area. Press {shortcut} again before dragging to capture the whole screen.")
        };
        let recording = if self.settings.topbar_icons.recording {
            "Tap the record button in the top bar to start. Tap it again to stop."
        } else {
            "Enable the record button in Multitask settings. Tap it to start or stop."
        };
        let rows = [
            ("Resize a window", "Hold either bottom corner for 2 seconds, then drag."),
            ("Take a screenshot", screenshot.as_str()),
            ("Record the screen", recording),
            ("Show the top bar in fullscreen", "Move or swipe down 100 pixels from the top edge. The bar stays up for 10 seconds."),
        ];
        let mut y = 55;
        for (title, body) in rows {
            c.draw_text(&self.bold, title, 20, y, 14.0, INK);
            y += 19;
            let mut line = String::new();
            for word in body.split_whitespace() {
                let next = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
                if !line.is_empty() && measure_text(&self.regular, &next, 12.5) > i32::from(w) - 40 {
                    c.draw_text(&self.regular, &line, 20, y, 12.5, MUTED);
                    y += 16 + crate::scale::text_extra() as i32 / 2;
                    line = word.to_owned();
                } else { line = next; }
            }
            c.draw_text(&self.regular, &line, 20, y, 12.5, MUTED);
            y += 27;
        }
        let bottom = i32::from(h) - 42;
        c.draw_round_rect(i32::from(w) - 100, bottom, 80, 30, 8, Color::rgb(181, 237, 224));
        c.draw_text_center(&self.bold, "Got it", i32::from(w) - 60, bottom + 6, 13.0, INK);
        if !self.shape_supported && self.startup_badge_until.is_some() {
            let (bw, bh) = self.badge_size();
            self.draw_badge(&mut c, (i32::from(w) - i32::from(bw)) / 2, (i32::from(h) - i32::from(bh)) / 2);
        }
        self.upload_canvas(self.ui.welcome, &c)
    }

    pub(crate) fn welcome_press(&mut self, ev: ButtonPressEvent) -> AnyResult<bool> {
        if !self.welcome_visible { return Ok(false); }
        let on_card = ev.event == self.ui.welcome || ev.event == self.root && ev.child == self.ui.welcome;
        if on_card && ev.event == self.root {
            self.allow_pointer(Allow::REPLAY_POINTER, ev.time)?;
            return Ok(true);
        }
        let (_, _, w, h) = self.welcome_geometry();
        if !on_card || ev.detail == 1 && ev.event_y >= h as i16 - 46 && ev.event_x >= w as i16 - 104 {
            self.welcome_visible = false;
            self.conn.unmap_window(self.ui.welcome)?;
        }
        Ok(on_card)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fullscreen_requires_edge_and_expires_once() {
        let now = Instant::now();
        let mut g = FullscreenGesture::default();
        assert!(!g.observe(Some(1), Some(110), now));
        assert!(!g.observe(Some(1), Some(2), now));
        assert!(!g.observe(Some(1), Some(60), now));
        assert!(g.observe(Some(1), Some(100), now));
        assert!(!g.observe(Some(1), Some(101), now + Duration::from_secs(9)));
        assert!(g.observe(Some(1), None, now + Duration::from_secs(10)));
        assert!(g.visible_until.is_none());
        assert!(!g.observe(Some(1), Some(0), now + Duration::from_secs(11)));
        assert!(!g.observe(Some(2), Some(100), now + Duration::from_secs(11)));
    }
}
