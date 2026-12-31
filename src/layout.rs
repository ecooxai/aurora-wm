use std::borrow::Cow;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::env;
use std::ffi::CString;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io;
use std::io::Read;
use std::os::fd::RawFd;
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
use std::process;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use image::imageops::FilterType;
use rusttype::{Font, Scale, point};
use time::OffsetDateTime;
use x11rb::CURRENT_TIME;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::errors::ReplyError;
use x11rb::image::{BitsPerPixel, Image, ImageOrder as XrbImageOrder, ScanlinePad};
use x11rb::protocol::composite::{self, ConnectionExt as CompositeConnectionExt};
use x11rb::protocol::screensaver::ConnectionExt as ScreenSaverConnectionExt;
use x11rb::protocol::shape::{self, ConnectionExt as ShapeConnectionExt};
use x11rb::protocol::xfixes::{self, ConnectionExt as XFixesConnectionExt};
use x11rb::protocol::xproto::ConnectionExt as XprotoConnectionExt;
use x11rb::protocol::xproto::*;
use x11rb::protocol::{ErrorKind, Event};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as WrapperConnectionExt;

type AnyResult<T> = Result<T, Box<dyn std::error::Error>>;
use crate::*;
use crate::wm_extras::*;
use crate::canvas::*;
use crate::model::*;
use crate::wm_core::*;
use crate::events::*;
use crate::clients::*;
use crate::draw_chrome::*;
use crate::draw_settings::*;
use crate::workspaces::*;
use crate::clipboard_ui::*;
use crate::wifi_ui::*;
use crate::settings_events::*;
use crate::keys::*;
use crate::dock_menus::*;
use crate::folder_ui::*;
use crate::screenshot::*;
use crate::terminal_ui::*;
use crate::folder_actions::*;
use crate::media_ui::*;
use crate::system_apply::*;
use crate::draw_helpers::*;
use crate::pixels::*;
use crate::system::*;
use crate::textutil::*;
use crate::procutil::*;
use crate::files::*;

fn settings_vertical_bounds(screen_height: u16) -> (i16, u16) {
    let height = 578.min(screen_height.saturating_sub(TOPBAR_HEIGHT + 2 * SETTINGS_MARGIN))
        .max(440.min(screen_height));
    let y = (TOPBAR_HEIGHT + SETTINGS_MARGIN).min(screen_height - height);
    (y as i16, height)
}

impl Aurora {
    pub(crate) fn resize_to_root(&mut self) -> AnyResult<()> {
        let geom = self.conn.get_geometry(self.root)?.reply()?;
        if geom.width == self.screen_width && geom.height == self.screen_height {
            return Ok(());
        }
        self.screen_width = geom.width;
        crate::scale::fit_text_to_screen(crate::scale::px_len(u32::from(geom.width)) as u16, crate::scale::px_len(u32::from(geom.height)) as u16);
        self.screen_height = geom.height;
        self.refresh_outputs_at = Some(Instant::now() + Duration::from_millis(100));
        self.wallpaper_cache = vec![None; WALLPAPERS.len()];
        self.wallpaper_pixels = std::sync::Arc::new(render_wallpaper_pixels(
            WALLPAPERS[self.wallpaper_index].bytes,
            self.screen_width,
            self.screen_height,
        )?);
        self.wallpaper_cache[self.wallpaper_index] = Some(self.wallpaper_pixels.clone());
        self.hide_dock_more_menu()?;
        self.hide_recording_menu()?;
        self.hide_tooltip()?;
        let dock = self.dock_geometry();
        let settings = self.settings_geometry();
        let folder = self.folder_geometry();
        let terminal = self.folder_terminal_geometry();
        let menu = self.app_menu_geometry();
        let clipboard_menu = self.clipboard_menu_geometry();
        self.conn.configure_window(
            self.ui.topbar,
            &ConfigureWindowAux::new()
                .x(0)
                .y(0)
                .width(u32::from(self.screen_width))
                .height(u32::from(TOPBAR_HEIGHT)),
        )?;
        self.conn.configure_window(
            self.ui.dock,
            &ConfigureWindowAux::new()
                .x(i32::from(dock.0))
                .y(i32::from(dock.1))
                .width(u32::from(dock.2))
                .height(u32::from(dock.3)),
        )?;
        self.conn.configure_window(
            self.ui.settings,
            &ConfigureWindowAux::new()
                .x(i32::from(settings.0))
                .y(i32::from(settings.1))
                .width(u32::from(settings.2))
                .height(u32::from(settings.3)),
        )?;
        self.conn.configure_window(
            self.ui.folder,
            &ConfigureWindowAux::new()
                .x(i32::from(folder.0))
                .y(i32::from(folder.1))
                .width(u32::from(folder.2))
                .height(u32::from(folder.3)),
        )?;
        self.conn.configure_window(
            self.ui.folder_terminal,
            &ConfigureWindowAux::new()
                .x(i32::from(terminal.0))
                .y(i32::from(terminal.1))
                .width(u32::from(terminal.2))
                .height(u32::from(terminal.3)),
        )?;
        self.conn.configure_window(
            self.ui.app_menu,
            &ConfigureWindowAux::new()
                .x(i32::from(menu.0))
                .y(i32::from(menu.1))
                .width(u32::from(menu.2))
                .height(u32::from(menu.3)),
        )?;
        let aurora_menu = self.aurora_menu_geometry();
        self.conn.configure_window(
            self.ui.aurora_menu,
            &ConfigureWindowAux::new()
                .x(i32::from(aurora_menu.0))
                .y(i32::from(aurora_menu.1))
                .width(u32::from(aurora_menu.2))
                .height(u32::from(aurora_menu.3)),
        )?;
        self.conn.configure_window(
            self.ui.clipboard_menu,
            &ConfigureWindowAux::new()
                .x(i32::from(clipboard_menu.0))
                .y(i32::from(clipboard_menu.1))
                .width(u32::from(clipboard_menu.2))
                .height(u32::from(clipboard_menu.3)),
        )?;
        self.conn.configure_window(
            self.ui.screenshot_overlay,
            &ConfigureWindowAux::new()
                .x(0)
                .y(0)
                .width(u32::from(self.screen_width))
                .height(u32::from(self.screen_height)),
        )?;
        for (idx, window) in self.ui.media.iter().copied().enumerate() {
            let media = self.media_geometry(idx);
            self.conn.configure_window(
                window,
                &ConfigureWindowAux::new()
                    .x(i32::from(media.0))
                    .y(i32::from(media.1))
                    .width(u32::from(media.2))
                    .height(u32::from(media.3)),
            )?;
        }
        if self.startup_badge_until.is_some() && self.shape_supported {
            self.position_startup_badge()?;
        }
        self.refit_touch_keyboard()?;
        self.redraw_everything()?;
        Ok(())
    }

    pub(crate) fn raise_ui(&self) -> AnyResult<()> {
        if self.settings_visible {
            self.conn.configure_window(
                self.ui.settings,
                &ConfigureWindowAux::new().stack_mode(if self.settings_front {
                    StackMode::ABOVE
                } else {
                    StackMode::BELOW
                }),
            )?;
        }
        self.conn.configure_window(
            self.ui.folder,
            &ConfigureWindowAux::new().stack_mode(if self.folder_front {
                StackMode::ABOVE
            } else {
                StackMode::BELOW
            }),
        )?;
        if self.folder_terminal.visible {
            self.conn.configure_window(
                self.ui.folder_terminal,
                &ConfigureWindowAux::new().stack_mode(if self.folder_front {
                    StackMode::ABOVE
                } else {
                    StackMode::BELOW
                }),
            )?;
        }
        for (idx, window) in self.ui.media.iter().copied().enumerate() {
            if self.media_slots.get(idx).and_then(|m| m.as_ref()).is_some() {
                self.conn.configure_window(
                    window,
                    &ConfigureWindowAux::new().stack_mode(if self.media_front_slot == Some(idx) {
                        StackMode::ABOVE
                    } else {
                        StackMode::BELOW
                    }),
                )?;
            }
        }
        if self.screenshot_mode {
            self.conn.configure_window(
                self.ui.screenshot_overlay,
                &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
            )?;
            self.conn.configure_window(
                self.ui.topbar,
                &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
            )?;
        }
        self.raise_chrome()?;
        if self.app_menu_visible {
            self.conn.configure_window(
                self.ui.app_menu,
                &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
            )?;
        }
        if self.aurora_menu_visible {
            self.conn.configure_window(
                self.ui.aurora_menu,
                &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
            )?;
        }
        if self.recording_menu_visible {
            self.conn.configure_window(
                self.ui.recording_menu,
                &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
            )?;
        }
        if self.clipboard_menu_visible {
            self.conn.configure_window(
                self.ui.clipboard_menu,
                &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
            )?;
        }
        self.raise_touch_keyboard()?;
        Ok(())
    }

    pub(crate) fn raise_chrome(&self) -> AnyResult<()> {
        if self.startup_badge_until.is_some() && self.shape_supported && !self.screen_asleep {
            self.conn.configure_window(self.ui.startup_badge, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE))?;
        }
        if self.switcher_until.is_some() {
            self.conn.configure_window(self.ui.app_switcher, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE))?;
        }
        let fullscreen = self.front_fullscreen();
        for (window, above) in [(self.ui.dock, fullscreen.is_none()), (self.ui.topbar, self.topbar_revealed())] {
            let stack = if let Some((_, frame)) = fullscreen.filter(|_| !above) {
                ConfigureWindowAux::new().sibling(frame).stack_mode(StackMode::BELOW)
            } else {
                ConfigureWindowAux::new().stack_mode(StackMode::ABOVE)
            };
            self.conn.configure_window(window, &stack)?;
        }
        if self.app_menu_visible {
            self.conn.configure_window(
                self.ui.app_menu,
                &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
            )?;
        }
        if self.aurora_menu_visible {
            self.conn.configure_window(
                self.ui.aurora_menu,
                &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
            )?;
        }
        if self.recording_menu_visible {
            self.conn.configure_window(
                self.ui.recording_menu,
                &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
            )?;
        }
        if self.clipboard_menu_visible {
            self.conn.configure_window(
                self.ui.clipboard_menu,
                &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
            )?;
        }
        if self.dock_more_visible {
            self.conn.configure_window(
                self.ui.dock_more_menu,
                &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
            )?;
        }
        self.raise_touch_keyboard()?;
        Ok(())
    }

    pub(crate) fn raise_media(&self) -> AnyResult<()> {
        if let Some(slot) = self.media_front_slot {
            self.conn.configure_window(
                self.ui.media[slot],
                &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
            )?;
        }
        self.raise_chrome()
    }

    pub(crate) fn upload_canvas(&self, drawable: Drawable, canvas: &Canvas) -> AnyResult<()> {
        self.upload_canvas_at(drawable, canvas, 0, 0)
    }

    pub(crate) fn upload_canvas_at(
        &self,
        drawable: Drawable,
        canvas: &Canvas,
        x: i32,
        y: i32,
    ) -> AnyResult<()> {
        // Canvas data is physical; place it at the physical offset.
        let img = Image::new(
            canvas.pw,
            canvas.ph,
            ScanlinePad::Pad32,
            self.depth,
            BitsPerPixel::B32,
            XrbImageOrder::LsbFirst,
            Cow::Borrowed(&canvas.data),
        )?;
        img.put(
            &*self.conn,
            drawable,
            self.gc,
            crate::scale::px(x) as i16,
            crate::scale::px(y) as i16,
        )?;
        Ok(())
    }

    pub(crate) fn draw_xor_rects(&self, drawable: Drawable, rects: &[Rectangle]) -> AnyResult<()> {
        if rects.is_empty() {
            return Ok(());
        }
        self.conn.change_gc(
            self.gc,
            &ChangeGCAux::new()
                .function(GX::XOR)
                .foreground(0x00af_e5f5)
                .line_width(2),
        )?;
        self.conn.poly_fill_rectangle(drawable, self.gc, rects)?;
        self.conn.change_gc(
            self.gc,
            &ChangeGCAux::new()
                .function(GX::COPY)
                .foreground(0)
                .line_width(1),
        )?;
        Ok(())
    }

    pub(crate) fn atom(&self, name: &[u8]) -> AnyResult<Atom> {
        if let Some(&atom) = self.atoms.borrow().get(name) {
            return Ok(atom);
        }
        let atom = self.conn.intern_atom(false, name)?.reply()?.atom;
        self.atoms.borrow_mut().insert(name.to_vec(), atom);
        Ok(atom)
    }

    /// The client's own icon, or its desktop entry's, scaled to `size`.
    fn client_icon_pixels(&self, window: Window, size: i32) -> Option<std::rc::Rc<Vec<u8>>> {
        if let Some(icon) = self.client_props.borrow().get(&window).and_then(|props| props.icons.get(&size)) {
            return icon.clone();
        }
        let icon = self
            .read_window_icon(window, size)
            .or_else(|| {
                let title = self.window_title(window).to_ascii_lowercase();
                resolve_window_icon(&self.window_class(window), &title)
                    .and_then(|path| fs::read(path).ok())
                    .and_then(|bytes| decode_icon_pixels(&bytes, size).ok())
            })
            .map(std::rc::Rc::new);
        if self.clients.contains_key(&window) {
            self.client_props.borrow_mut().entry(window).or_default().icons.insert(size, icon.clone());
        }
        icon
    }

    /// Best `_NET_WM_ICON` image, scaled to the physical size of `size`.
    fn read_window_icon(&self, window: Window, size: i32) -> Option<Vec<u8>> {
        let atom = self.atom(b"_NET_WM_ICON").ok()?;
        let reply = self
            .conn
            .get_property(false, window, atom, AtomEnum::CARDINAL, 0, 1 << 20)
            .ok()?
            .reply()
            .ok()?;
        let data = reply.value32()?.collect::<Vec<_>>();
        let target = crate::scale::px_len(size.max(1) as u32);
        let (start, w, h) = best_icon(&data, target)?;
        let mut rgba = Vec::with_capacity(w * h * 4);
        for &argb in &data[start..start + w * h] {
            let [a, r, g, b] = argb.to_be_bytes();
            rgba.extend([r, g, b, a]);
        }
        let image = image::RgbaImage::from_raw(w as u32, h as u32, rgba)?;
        Some(image::imageops::resize(&image, target, target, FilterType::Triangle).into_raw())
    }

    /// Paints a client's icon in a `size` square; in dark grey when the window is
    /// not focused.
    pub(crate) fn paint_task_icon(&self, c: &mut Canvas, window: Window, x: i32, y: i32, size: i32, focused: bool) {
        c.gray = !focused;
        if self.is_files_client(window) {
            draw_folder_icon_sized(c, x + size / 2, y + size / 2, size);
        } else if let Some(pixels) = self.client_icon_pixels(window, size) {
            let target = crate::scale::px_len(size.max(1) as u32);
            c.paint_rgba_image(&pixels, target, target, x, y, size, size, false);
        } else {
            let mapped = self.clients.get(&window).is_some_and(|info| info.mapped);
            let title = self.window_title(window);
            if size <= 32 {
                draw_client_task_icon(c, &self.bold, x + size / 2, y + size / 2, mapped, &title);
            } else {
                c.draw_round_rect(x, y, size, size, size / 5, BLUE_LIGHT);
                let initials = title.chars().filter(|ch| ch.is_alphanumeric()).take(2).collect::<String>();
                let text = size as f32 * 0.42;
                c.draw_text_center(&self.bold, &initials, x + size / 2, y + size / 2 - (text * 0.6) as i32, text, INK);
            }
        }
        c.gray = false;
    }

    pub(crate) fn dock_geometry(&self) -> (i16, i16, u16, u16) {
        let buttons = self.dock_button_count();
        let width = (buttons as i32 * DOCK_STRIDE - (DOCK_STRIDE - DOCK_ICON_SIZE))
            .max(DOCK_ICON_SIZE) as u16;
        let width = width.min(self.screen_width);
        let x = ((self.screen_width.saturating_sub(width)) / 2) as i16;
        let y = self
            .screen_height
            .saturating_sub(DOCK_HEIGHT + DOCK_BOTTOM_MARGIN) as i16;
        (x, y, width, DOCK_HEIGHT)
    }

    pub(crate) fn settings_geometry(&self) -> (i16, i16, u16, u16) {
        let width = SETTINGS_TARGET_WIDTH
            .min(self.screen_width.saturating_sub(SETTINGS_MARGIN * 2))
            .max(SETTINGS_MIN_WIDTH.min(self.screen_width));
        let (y, height) = settings_vertical_bounds(self.screen_height);
        // Docked against the right edge, under the topbar icons that open it.
        let x = self.screen_width.saturating_sub(width + SETTINGS_EDGE_GAP) as i16;
        (x, y, width, height)
    }

    pub(crate) fn folder_geometry(&self) -> (i16, i16, u16, u16) {
        let width = self
            .folder_width
            .min(self.screen_width.saturating_sub(48))
            .max(FOLDER_MIN_WIDTH.min(self.screen_width));
        let height = self
            .folder_height
            .min(
                self.screen_height
                    .saturating_sub(TOPBAR_HEIGHT + DOCK_HEIGHT + 48),
            )
            .max(FOLDER_MIN_HEIGHT.min(self.screen_height));
        (24, (TOPBAR_HEIGHT + 26) as i16, width, height)
    }

    pub(crate) fn folder_terminal_geometry(&self) -> (i16, i16, u16, u16) {
        let folder = self.folder_geometry();
        let y = i32::from(folder.1) + i32::from(folder.3) + 8;
        let available = i32::from(self.screen_height).saturating_sub(y + 50);
        let width = self
            .folder_terminal_width
            .min(self.screen_width.saturating_sub(48))
            .max(TERMINAL_MIN_WIDTH.min(self.screen_width));
        let height = self
            .folder_terminal_height
            .min(available.max(i32::from(TERMINAL_MIN_HEIGHT)) as u16)
            .max(TERMINAL_MIN_HEIGHT.min(self.screen_height));
        (folder.0, y as i16, width, height)
    }

    pub(crate) fn ui_bottom_right_resize_hit(&self, target: UiResizeTarget, x: i16, y: i16) -> bool {
        let (_, _, width, height) = match target {
            UiResizeTarget::Folder => self.folder_geometry(),
            UiResizeTarget::FolderTerminal => self.folder_terminal_geometry(),
        };
        let width = i16::try_from(width).unwrap_or(i16::MAX);
        let height = i16::try_from(height).unwrap_or(i16::MAX);
        x >= width - RESIZE_CORNER && y >= height - RESIZE_CORNER
    }

    pub(crate) fn app_menu_geometry(&self) -> (i16, i16, u16, u16) {
        let width = if self.app_menu_more { 700u16 } else { 420u16 }
            .min(self.screen_width.saturating_sub(36));
        let height = if self.app_menu_more { 540u16 } else { 410u16 }
            .min(self.screen_height.saturating_sub(TOPBAR_HEIGHT + DOCK_HEIGHT + 24));
        let dock = self.dock_geometry();
        let x = if self.dock_is_merged() { 12 } else { dock.0.max(18) }
            .min(self.screen_width.saturating_sub(width + 12) as i16);
        let y = if self.dock_is_merged() { TOPBAR_HEIGHT as i16 + 8 } else { dock.1.saturating_sub(height as i16 + 10) };
        (x, y, width, height)
    }

    pub(crate) fn aurora_menu_geometry(&self) -> (i16, i16, u16, u16) {
        let width = 390u16.min(self.screen_width.saturating_sub(24)).max(260);
        let height = if self.aurora_menu_about {
            276
        } else if self.aurora_menu_restart_confirm {
            220
        } else {
            168
        };
        (12, TOPBAR_HEIGHT as i16 + 8, width, height)
    }

    pub(crate) fn clipboard_menu_geometry(&self) -> (i16, i16, u16, u16) {
        let width = CLIPBOARD_MENU_WIDTH
            .min(self.screen_width.saturating_sub(24))
            .max(260.min(self.screen_width));
        let height = if self.clipboard_history.is_empty() {
            170
        } else {
            (CLIPBOARD_MENU_LIST_TOP + 8 + self.clipboard_page_content_height() + 10) as u16
        };
        let controls = self.topbar_controls();
        // A hidden clipboard icon has no centre: open beside the tray instead.
        let anchor = if topbar_icon_shown(controls.clipboard_x) { controls.clipboard_x } else { controls.tray_left };
        let mut x = anchor - i32::from(width) / 2;
        let max_x = i32::from(self.screen_width.saturating_sub(width)).saturating_sub(12);
        x = x.max(12).min(max_x.max(12));
        (x as i16, TOPBAR_HEIGHT as i16 + 4, width, height)
    }

    pub(crate) fn media_geometry(&self, slot: usize) -> (i16, i16, u16, u16) {
        let folder = self.folder_geometry();
        let width = MEDIA_WIDTH
            .min(self.screen_width.saturating_sub(48))
            .max(320.min(self.screen_width));
        let height = folder
            .3
            .min(self.screen_height.saturating_sub(TOPBAR_HEIGHT + 56))
            .max(300.min(self.screen_height));
        let desired_x = i32::from(folder.0) + i32::from(folder.2);
        let max_x = i32::from(self.screen_width.saturating_sub(width));
        let x = desired_x.min(max_x).max(0) as i16;
        let y = i32::from(folder.1) + (slot.min(4) as i32 * 10);
        (x, y as i16, width, height)
    }

    /// Buttons for running apps that fit between the workspaces and the clock.
    pub(crate) fn topbar_task_capacity(&self) -> usize {
        self.topbar_tasks_fitting(self.topbar_controls().tray_left)
    }

    pub(crate) fn topbar_tasks_fitting(&self, tray_left: i32) -> usize {
        let clock_width = measure_text(&self.regular, &format_clock(), 16.0) + 12;
        dock_slot_capacity(tray_left - 24 - clock_width - self.topbar_tasks_x(), TOPBAR_TASK_STRIDE)
    }

    pub(crate) fn dock_is_merged(&self) -> bool {
        // Keep space for a task and the overflow menu beside the workspaces and clock.
        self.settings.dock_in_topbar && self.topbar_task_capacity() >= 2
    }

    pub(crate) fn dock_pinned_count(&self) -> usize {
        if self.dock_is_merged() { 0 } else { 2 }
    }

    pub(crate) fn topbar_tasks_x(&self) -> i32 {
        self.workspaces_end_x() + 14
    }

    pub(crate) fn dock_task_limit(&self) -> usize {
        let capacity = if self.dock_is_merged() {
            self.topbar_task_capacity()
        } else {
            dock_slot_capacity(i32::from(self.screen_width.saturating_sub(24)), DOCK_STRIDE).max(4)
        };
        visible_tasks(self.task_client_windows().len(), capacity.saturating_sub(self.dock_pinned_count()))
    }

    pub(crate) fn dock_button_count(&self) -> usize {
        let count = self.task_client_windows().len();
        let limit = self.dock_task_limit();
        self.dock_pinned_count() + count.min(limit) + usize::from(count > limit)
    }

    pub(crate) fn is_files_client(&self, window: Window) -> bool {
        self.window_class(window).split('\0')
            .any(|part| matches!(part, "aurora-files" | "aurora files" | "aurorafiles"))
    }

    pub(crate) fn builtin_window_is_front(&self) -> bool {
        (self.settings_visible && self.settings_front)
            || self.folder_front
            || (self.media_front && self.media_front_slot
                .and_then(|slot| self.media_slots.get(slot))
                .is_some_and(|media| media.is_some()))
    }

    pub(crate) fn files_client_is_active(&self) -> bool {
        !self.builtin_window_is_front()
            && self.active_client.is_some_and(|window| {
                self.clients.get(&window)
                    .is_some_and(|info| info.mapped && self.client_on_active_workspace(info))
                    && self.is_files_client(window)
            })
    }

    pub(crate) fn files_client_window(&self) -> Option<Window> {
        self.clients.keys().copied().filter(|window| self.is_files_client(*window))
            .max_by_key(|window| {
                let info = &self.clients[window];
                (self.client_on_active_workspace(info),
                    self.window_title(*window).starts_with("Aurora Files"),
                    self.active_client == Some(*window),
                    self.focus_history.iter().rposition(|candidate| candidate == window),
                    *window)
            })
    }

    pub(crate) fn workspace_client_windows(&self) -> Vec<Window> {
        let mut windows = self.clients.iter()
            .filter_map(|(&window, info)| self.client_on_active_workspace(info).then_some(window))
            .collect::<Vec<_>>();
        windows.sort_unstable();
        windows
    }

    pub(crate) fn task_client_windows(&self) -> Vec<Window> {
        let mut windows = self.workspace_client_windows();
        // Only the separate dock has a pinned Files launcher.
        if !self.dock_is_merged() {
            windows.retain(|&window| !self.is_files_client(window));
        }
        windows
    }

    pub(crate) fn dock_more_menu_geometry(&self) -> (i16, i16, u16, u16) {
        let (dx, dy, dw, _) = self.dock_geometry();
        let overflow = self.dock_pinned_count() + self.dock_task_limit();
        let center_x = if self.dock_is_merged() {
            self.topbar_tasks_x() + overflow as i32 * TOPBAR_TASK_STRIDE + TOPBAR_TASK_SIZE / 2
        } else {
            i32::from(dx) + (overflow as i32 * DOCK_STRIDE).min(i32::from(dw).saturating_sub(DOCK_ICON_SIZE)) + DOCK_ICON_SIZE / 2
        };
        let hidden = self.task_client_windows().len().saturating_sub(self.dock_task_limit());
        let width = 240u16.min(self.screen_width.saturating_sub(24).max(1));
        let available_height = if self.dock_is_merged() {
            self.screen_height.saturating_sub(TOPBAR_HEIGHT + 20)
        } else {
            (i32::from(dy) - i32::from(TOPBAR_HEIGHT) - 16).max(1) as u16
        };
        let rows = dock_overflow_visible_rows(available_height).min(hidden.max(1));
        let height = (rows.saturating_mul(40) + 16).min(usize::from(available_height)).max(1) as u16;
        let x = (center_x - i32::from(width) / 2).clamp(0, i32::from(self.screen_width.saturating_sub(width)));
        let y = if self.dock_is_merged() {
            i32::from(TOPBAR_HEIGHT) + 8
        } else {
            (i32::from(dy) - i32::from(height) - 8).max(0)
        }.min(i32::from(self.screen_height.saturating_sub(height)));
        (x as i16, y as i16, width, height)
    }

    pub(crate) fn dock_more_visible_rows(&self) -> usize {
        dock_overflow_visible_rows(self.dock_more_menu_geometry().3)
    }

    pub(crate) fn client_key_for(&self, window: Window) -> Option<Window> {
        if self.clients.contains_key(&window) {
            return Some(window);
        }
        self.clients
            .iter()
            .find_map(|(client, info)| (info.frame == window).then_some(*client))
    }

    pub(crate) fn client_or_ancestor_key_for(&self, window: Window) -> Option<Window> {
        if let Some(client) = self.client_key_for(window) {
            return Some(client);
        }
        let mut current = window;
        for _ in 0..8 {
            let Ok(cookie) = self.conn.query_tree(current) else {
                return None;
            };
            let Ok(reply) = cookie.reply() else {
                return None;
            };
            if reply.parent == self.root || reply.parent == x11rb::NONE {
                return self.client_key_for(reply.parent);
            }
            if let Some(client) = self.client_key_for(reply.parent) {
                return Some(client);
            }
            current = reply.parent;
        }
        None
    }

    pub(crate) fn is_ui_window(&self, window: Window) -> bool {
        window == self.ui.topbar
            || window == self.ui.dock
            || window == self.ui.settings
            || window == self.ui.folder
            || window == self.ui.folder_terminal
            || window == self.ui.recording_notice
            || window == self.ui.recording_menu
            || window == self.ui.screenshot_overlay
            || window == self.ui.app_menu
            || window == self.ui.aurora_menu
            || window == self.ui.clipboard_menu
            || window == self.ui.dock_more_menu
            || window == self.ui.title_menu
            || window == self.ui.hold_menu
            || window == self.ui.startup_badge
            || window == self.ui.app_switcher
            || window == self.ui.welcome
            || window == self.ui.confirm_dialog
            || window == self.ui.tooltip
            || self.ui.media.contains(&window)
            || (window != x11rb::NONE && self.osk.window_id() == Some(window))
    }

    pub(crate) fn media_slot_for_window(&self, window: Window) -> Option<usize> {
        self.ui.media.iter().position(|&media| media == window)
    }
}


/// Offset and size of the `_NET_WM_ICON` image to scale to `target` pixels:
/// the smallest that is large enough, else the largest.
fn best_icon(data: &[u32], target: u32) -> Option<(usize, usize, usize)> {
    let mut pos = 0usize;
    let mut best: Option<(usize, usize, usize)> = None;
    while pos + 2 <= data.len() {
        let (w, h) = (data[pos] as usize, data[pos + 1] as usize);
        pos += 2;
        let count = w.saturating_mul(h);
        if count == 0 || count > data.len() - pos {
            break;
        }
        let (side, enough) = (w.min(h), w.min(h) >= target as usize);
        if best.is_none_or(|(_, bw, bh)| {
            let best_side = bw.min(bh);
            if enough { best_side < target as usize || side < best_side } else { side > best_side }
        }) {
            best = Some((pos, w, h));
        }
        pos += count;
    }
    best
}

#[cfg(test)]
mod icon_tests {
    use super::best_icon;

    #[test]
    fn icon_choice_prefers_the_smallest_large_enough_image() {
        let mut data = Vec::new();
        for side in [16u32, 64, 32, 128] {
            data.extend([side, side]);
            data.extend(vec![0; (side * side) as usize]);
        }
        let side = |target| best_icon(&data, target).unwrap().1;
        assert_eq!((side(24), side(48), side(96), side(256)), (32, 64, 128, 128));
        assert_eq!(best_icon(&[u32::MAX, u32::MAX, 0], 24), None);
        assert_eq!(best_icon(&[], 24), None);
    }
}

/// Apps with a button of their own in `slots` places: all of them when they
/// fit; otherwise the last place is the button for the rest.
fn visible_tasks(count: usize, slots: usize) -> usize {
    if count <= slots.min(10) { count } else { slots.saturating_sub(1).min(10) }
}

fn dock_slot_capacity(available_width: i32, stride: i32) -> usize {
    (available_width.max(0) / stride.max(1)) as usize
}

fn dock_overflow_visible_rows(height: u16) -> usize {
    (usize::from(height.saturating_sub(16)) / 40).max(1)
}

#[cfg(test)]
mod dock_layout_tests {
    use super::*;

    #[test]
    fn settings_panel_stays_inside_short_screens() {
        assert_eq!(settings_vertical_bounds(1080), (64, 578));
        assert_eq!(settings_vertical_bounds(480), (40, 440));
        assert_eq!(settings_vertical_bounds(440), (0, 440));
        assert_eq!(settings_vertical_bounds(320), (0, 320));
    }

    #[test]
    fn apps_use_every_place_before_a_menu_takes_one() {
        assert_eq!([0, 1, 3, 4, 5, 9].map(|n| super::visible_tasks(n, 4)), [0, 1, 3, 4, 3, 3]);
        assert_eq!(super::visible_tasks(12, 20), 10);
        assert_eq!(super::visible_tasks(2, 0), 0);
    }

    #[test]
    fn task_slots_and_overflow_rows_stay_within_available_space() {
        assert_eq!(dock_slot_capacity(-40, 38), 0);
        assert_eq!(dock_slot_capacity(75, 38), 1);
        assert_eq!(dock_slot_capacity(76, 38), 2);
        assert_eq!(dock_overflow_visible_rows(756), 18);
        assert_eq!(dock_overflow_visible_rows(56), 1);
        assert_eq!(dock_overflow_visible_rows(0), 1);
    }
}
