//! The Alt+Tab overlay: the chosen app large in the middle of the screen, the
//! apps that follow it smaller on its right.

use crate::*;

const MAIN_W: i32 = 208;
const NEXT_W: i32 = 92;
const PANEL_H: i32 = 188;
const MAIN_ICON: i32 = 96;
const NEXT_ICON: i32 = 48;
const MAX_NEXT: i32 = 5;
const MIN_VISIBLE: Duration = Duration::from_millis(600);

/// Left edge, width and number of following apps of the overlay. The chosen
/// app's cell is centred on the screen.
fn switcher_layout(screen: i32, windows: usize) -> (i32, i32, usize) {
    let main = MAIN_W.min(screen);
    let left = (screen - main) / 2;
    let room = ((screen - 8 - left - main) / NEXT_W).clamp(0, MAX_NEXT);
    let next = windows.saturating_sub(1).min(room as usize);
    (left, main + next as i32 * NEXT_W, next)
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
        let (x, w, _) = switcher_layout(i32::from(self.screen_width), self.alt_tab_windows.len());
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
        let (_, w, next) = switcher_layout(i32::from(self.screen_width), len);
        let main_w = w - next as i32 * NEXT_W;
        let mut c = Canvas::new(w as u16, PANEL_H as u16, Color::rgb(238, 246, 250));
        let label = |c: &mut Canvas, font: &Font<'static>, text: &str, cx: i32, y: i32, size: f32, width: i32, color| {
            c.draw_text_center(font, &crate::settings_list::fit(font, text, size, width), cx, y, size, color);
        };
        let current = self.alt_tab_windows[self.alt_tab_index % len];
        c.draw_round_rect(8, 8, main_w - 16, PANEL_H - 16, 14, Color::rgb(255, 255, 255));
        self.paint_task_icon(&mut c, current, (main_w - MAIN_ICON) / 2, 20, MAIN_ICON, true);
        label(&mut c, &self.bold, &self.switcher_name(current), main_w / 2, 124, 17.0, main_w - 32, INK);
        let title = self.window_title(current);
        let title = if title == self.switcher_name(current) { "" } else { &title };
        label(&mut c, &self.regular, title, main_w / 2, 150, 12.0, main_w - 32, MUTED);
        for i in 0..next {
            let window = self.alt_tab_windows[(self.alt_tab_index + 1 + i) % len];
            let x = main_w + i as i32 * NEXT_W;
            self.paint_task_icon(&mut c, window, x + (NEXT_W - NEXT_ICON) / 2, 50, NEXT_ICON, true);
            label(&mut c, &self.regular, &self.switcher_name(window), x + NEXT_W / 2, 106, 12.0, NEXT_W - 8, SOFT_INK);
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
    fn chosen_app_is_centred_and_followers_stay_on_screen() {
        for screen in [320, 540, 1000, 1920, 3840] {
            for windows in 1..12 {
                let (left, width, next) = switcher_layout(screen, windows);
                assert_eq!(left + (width - next as i32 * NEXT_W) / 2, screen / 2);
                assert!(left >= 0 && left + width <= screen);
                assert!(next < windows);
            }
        }
        assert_eq!(switcher_layout(1000, 9).2, 4);
    }

    #[test]
    fn app_names_come_from_the_class() {
        assert_eq!(app_name("navigator\0firefox\0", "Page"), "Firefox");
        assert_eq!(app_name("org.gnome.text-editor\0org.gnome.text-editor\0", ""), "Text Editor");
        assert_eq!(app_name("", "notes"), "Notes");
    }
}
