//! Finger scrolling for lists drawn by the WM. A touch reaches the WM as
//! button 1, so a press inside a scrollable list waits: moving scrolls the
//! list, letting go in place is the click.

use crate::*;

const PAN_START: i32 = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PanTarget {
    Settings,
    AppMenu,
    DockMore,
}

pub(crate) struct TouchPan {
    target: PanTarget,
    /// Press position inside the target window.
    x: i32,
    y: i32,
    drag: PanDrag,
}

struct PanDrag {
    last_y: i32,
    rest: i32,
    moved: bool,
}

impl PanDrag {
    fn new(y: i32) -> Self {
        Self { last_y: y, rest: 0, moved: false }
    }

    /// Whole steps of `unit` pixels to scroll down after the finger moved to `y`.
    fn advance(&mut self, y: i32, unit: i32) -> i32 {
        self.rest += self.last_y - y;
        self.last_y = y;
        if !self.moved {
            if self.rest.abs() <= PAN_START {
                return 0;
            }
            self.moved = true;
        }
        let steps = self.rest / unit.max(1);
        self.rest -= steps * unit.max(1);
        steps
    }
}

impl Aurora {
    /// Clicks at once, or starts a pan when the press is on a scrollable list.
    pub(crate) fn press_or_pan(&mut self, target: PanTarget, button: u8, x: i32, y: i32, root_y: i16) -> AnyResult<()> {
        let pannable = match target {
            PanTarget::Settings => self.settings_pan_unit(x, y).is_some(),
            PanTarget::AppMenu => self.app_menu_more && x >= 264 && y >= 88,
            PanTarget::DockMore => true,
        };
        if button == 1 && pannable {
            self.touch_pan = Some(TouchPan { target, x, y, drag: PanDrag::new(i32::from(root_y)) });
            return Ok(());
        }
        self.pan_click(target, button, x, y)
    }

    fn pan_click(&mut self, target: PanTarget, button: u8, x: i32, y: i32) -> AnyResult<()> {
        match target {
            PanTarget::Settings => self.handle_settings_click(x, y),
            PanTarget::AppMenu => self.handle_app_menu_click(button, x, y),
            PanTarget::DockMore => self.handle_dock_more_menu_press(button, x, y),
        }
    }

    pub(crate) fn update_touch_pan(&mut self, root_y: i16, down: bool) -> AnyResult<()> {
        let Some(mut pan) = self.touch_pan.take() else { return Ok(()) };
        let visible = match pan.target {
            PanTarget::Settings => self.settings_visible,
            PanTarget::AppMenu => self.app_menu_visible,
            PanTarget::DockMore => self.dock_more_visible,
        };
        if !visible {
            return Ok(());
        }
        let unit = match pan.target {
            PanTarget::Settings => self.settings_pan_unit(pan.x, pan.y).unwrap_or(1),
            PanTarget::AppMenu => 30,
            PanTarget::DockMore => 40,
        };
        let steps = pan.drag.advance(i32::from(root_y), unit);
        if steps != 0 {
            match pan.target {
                PanTarget::Settings => self.scroll_settings_steps(steps, pan.x, pan.y)?,
                PanTarget::AppMenu => self.scroll_app_menu(steps)?,
                PanTarget::DockMore => self.scroll_dock_more(steps)?,
            }
        }
        if down {
            self.touch_pan = Some(pan);
        } else if !pan.drag.moved {
            self.pan_click(pan.target, 1, pan.x, pan.y)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_movement_stays_a_click_and_larger_movement_scrolls_whole_rows() {
        let mut drag = PanDrag::new(200);
        assert_eq!((drag.advance(195, 30), drag.moved), (0, false));
        assert_eq!((drag.advance(180, 30), drag.moved), (0, true));
        assert_eq!(drag.advance(135, 30), 2);
        assert_eq!(drag.advance(200, 30), -2);
        assert_eq!(drag.advance(200, 30), 0);
    }
}
