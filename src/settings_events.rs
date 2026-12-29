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
use crate::keys::*;
use crate::dock_menus::*;
use crate::folder_ui::*;
use crate::screenshot::*;
use crate::terminal_ui::*;
use crate::folder_actions::*;
use crate::media_ui::*;
use crate::system_apply::*;
use crate::layout::*;
use crate::draw_helpers::*;
use crate::pixels::*;
use crate::system::*;
use crate::textutil::*;
use crate::procutil::*;
use crate::files::*;

impl Aurora {
    /// Kick off background loading of the slow data a settings tab needs.
    /// The tab draws immediately from `settings_cache` (showing a loading
    /// hint when empty) and is redrawn when the fresh data arrives.
    pub(crate) fn request_settings_data(&mut self, tab: SettingsTab) {
        match tab {
            SettingsTab::Audio => {
                if self.settings_data_pending & settings_pending::AUDIO == 0 && !self.audio_queue.busy() {
                    self.settings_data_pending |= settings_pending::AUDIO;
                    let version = self.audio_queue.version();
                    let tx = self.settings_data_tx.clone();
                    thread::spawn(move || {
                        let outputs = read_audio_devices(AudioDeviceKind::Output);
                        let default = outputs.iter().find(|d| d.is_default);
                        let (target, volume, muted) = if default.is_some() || outputs.is_empty() {
                            read_audio_level(default)
                        } else { (None, None, false) };
                        let _ = tx.send(SettingsData::Audio {
                            version,
                            volume,
                            muted,
                            target,
                            outputs,
                            inputs: read_audio_devices(AudioDeviceKind::Input),
                        });
                    });
                }
            }
            SettingsTab::Network => {
                if self.settings_data_pending & settings_pending::NETWORK == 0 {
                    self.settings_data_pending |= settings_pending::NETWORK;
                    let tx = self.settings_data_tx.clone();
                    thread::spawn(move || {
                        let _ = tx.send(SettingsData::Network(read_network_details()));
                    });
                }
            }
            SettingsTab::Bluetooth => {
                if self.settings_data_pending & settings_pending::BLUETOOTH == 0 {
                    self.settings_data_pending |= settings_pending::BLUETOOTH;
                    let tx = self.settings_data_tx.clone();
                    thread::spawn(move || {
                        let _ = tx.send(SettingsData::Bluetooth(read_bluetooth_devices()));
                    });
                }
            }
            SettingsTab::Startup => {
                if self.settings_data_pending & settings_pending::AUTOSTART == 0
                    && self.settings_cache.startup_updated.is_none_or(|t| t.elapsed() >= Duration::from_secs(10)) {
                    self.settings_data_pending |= settings_pending::AUTOSTART;
                    let tx = self.settings_data_tx.clone();
                    thread::spawn(move || {
                        let _ = tx.send(SettingsData::Startup(crate::startup_inventory::read()));
                    });
                }
            }
            SettingsTab::Power | SettingsTab::About => {
                if tab == SettingsTab::About && self.settings_cache.about.is_none() && self.settings_data_pending & settings_pending::ABOUT == 0 {
                    self.settings_data_pending |= settings_pending::ABOUT;
                    let peer = crate::panel::x_peer_pid(self);
                    let setup = self.conn.setup();
                    let vendor = String::from_utf8_lossy(&setup.vendor).into_owned();
                    let release = setup.release_number;
                    let tx = self.settings_data_tx.clone();
                    thread::spawn(move || { let _ = tx.send(SettingsData::About(crate::about::read(peer, &vendor, release))); });
                }
                if self.settings_data_pending & settings_pending::GPU == 0
                    && self.settings_cache.gpu_updated.is_none_or(|t| t.elapsed() >= Duration::from_secs(3)) {
                    self.settings_data_pending |= settings_pending::GPU;
                    let tx = self.settings_data_tx.clone();
                    thread::spawn(move || {
                        let _ = tx.send(SettingsData::GpuUsage(read_gpu_usage()));
                    });
                }
            }
            _ => {}
        }
    }

    /// Apply results from settings background loaders. Returns true when the
    /// visible settings tab was redrawn.
    pub(crate) fn poll_settings_data(&mut self) -> AnyResult<bool> {
        let mut redraw_tabs: [bool; 4] = [false; 4]; // audio, network, bt, startup
        let mut gpu_updated = false;
        let mut about_updated = false;
        let mut display_updated = false;
        let mut power_updated = false;
        loop {
            match self.settings_data_rx.try_recv() {
                Ok(SettingsData::Brightness { version, result }) => {
                    self.finish_brightness(version, result)?;
                    display_updated = true;
                }
                Ok(SettingsData::AudioApplied { version, status }) => {
                    self.finish_audio_job(version, status);
                    redraw_tabs[0] = true;
                }
                Ok(SettingsData::Displays { outputs, status, brightness_version }) => {
                    self.accept_outputs(outputs, status, brightness_version);
                    display_updated = true;
                }
                Ok(SettingsData::Audio {
                    version,
                    target,
                    volume,
                    muted,
                    outputs,
                    inputs,
                }) => {
                    self.settings_data_pending &= !settings_pending::AUDIO;
                    if !self.audio_queue.accepts_read(version) {
                        self.request_settings_data(SettingsTab::Audio);
                        continue;
                    }
                    self.audio_queue.accept_target();
                    self.settings_cache.audio_target = target;
                    self.settings_cache.audio_volume = Some(volume);
                    self.settings_cache.audio_muted = muted;
                    self.settings_cache.audio_outputs = Some(outputs);
                    self.settings_cache.audio_inputs = Some(inputs);
                    redraw_tabs[0] = true;
                }
                Ok(SettingsData::Network(details)) => {
                    self.settings_data_pending &= !settings_pending::NETWORK;
                    self.settings_cache.network_details = Some(details);
                    redraw_tabs[1] = true;
                }
                Ok(SettingsData::Bluetooth(devices)) => {
                    self.settings_data_pending &= !settings_pending::BLUETOOTH;
                    self.settings_cache.bluetooth_devices = Some(devices);
                    redraw_tabs[2] = true;
                }
                Ok(SettingsData::Startup(snapshot)) => {
                    self.settings_data_pending &= !settings_pending::AUTOSTART;
                    let entries = crate::settings_list::inventory_entries(snapshot);
                    self.settings.list.refresh_startup_detail(&entries);
                    self.settings_cache.startup = Some(entries);
                    self.settings_cache.startup_updated = Some(Instant::now());
                    redraw_tabs[3] = true;
                }
                Ok(SettingsData::About(session)) => {
                    self.settings_data_pending &= !settings_pending::ABOUT;
                    self.settings_cache.about = Some(session);
                    about_updated = true;
                }
                Ok(SettingsData::PowerMode { version, mode }) => {
                    power_updated |= self.accept_power_mode(version, mode);
                }
                Ok(SettingsData::GpuUsage(usage)) => {
                    self.settings_data_pending &= !settings_pending::GPU;
                    self.metrics.gpu_usage = usage.clone();
                    self.settings_cache.gpu_usage = Some(usage);
                    self.settings_cache.gpu_updated = Some(Instant::now());
                    gpu_updated = true;
                }
                Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => break,
            }
        }
        if !self.settings_visible {
            return Ok(false);
        }
        let should_redraw = match self.settings.tab {
            SettingsTab::Audio => redraw_tabs[0],
            SettingsTab::Network => redraw_tabs[1],
            SettingsTab::Bluetooth => redraw_tabs[2],
            SettingsTab::Startup => redraw_tabs[3],
            SettingsTab::Power => gpu_updated || power_updated,
            SettingsTab::About => about_updated || gpu_updated,
            SettingsTab::Display => display_updated,
            _ => false,
        };
        let found_more = self.settings.list.searching()
            && (redraw_tabs.contains(&true) || gpu_updated || about_updated || display_updated);
        let should_redraw = should_redraw || found_more;
        if should_redraw {
            self.redraw_settings()?;
        }
        Ok(should_redraw)
    }

    pub(crate) fn handle_multitask_click(&mut self, x: i32, y: i32) -> AnyResult<()> {
        let width = i32::from(self.settings_geometry().2);
        if x >= SIDEBAR_WIDTH + 24 && x <= width - 24 && (86..=132).contains(&y) {
            self.settings.dock_in_topbar = !self.settings.dock_in_topbar;
            save_app_commands(&self.settings)?;
            self.hide_app_menu()?;
            self.hide_dock_more_menu()?;
            self.redraw_dock()?;
            self.redraw_topbar()?;
            self.redraw_settings()?;
            self.raise_ui()?;
            return Ok(());
        }
        if let Some(index) = multitask_icon_at(x, y, width) {
            let icons = &mut self.settings.topbar_icons;
            let flag = match index {
                0 => &mut icons.keyboard,
                1 => &mut icons.clipboard,
                2 => &mut icons.screenshot,
                3 => &mut icons.recording,
                4 => &mut icons.display,
                5 => &mut icons.audio,
                _ => &mut icons.wifi,
            };
            *flag = !*flag;
            save_app_commands(&self.settings)?;
            self.hide_app_menu()?;
            self.hide_clipboard_menu()?;
            self.redraw_topbar()?;
            self.redraw_settings()?;
            self.raise_ui()?;
        }
        Ok(())
    }

    pub(crate) fn handle_settings_click(&mut self, x: i32, y: i32) -> AnyResult<()> {
        if self.settings_list_click(x, y)? { return Ok(()); }
        if self.settings.tab == SettingsTab::Power && self.settings.auto_power_saver_editing {
            let sx = SIDEBAR_WIDTH + 24;
            let input_x = sx + 16;
            let inside_input = y >= 132 && y <= 162 && x >= input_x && x <= input_x + 118;
            if !inside_input {
                self.settings.auto_power_saver_editing = false;
                self.conn
                    .set_input_focus(InputFocus::POINTER_ROOT, self.root, CURRENT_TIME)?;
            }
        }
        if x < SIDEBAR_WIDTH {
            let y = y + self.settings.sidebar_scroll.min(self.sidebar_scroll_max());
            if y < SETTINGS_SIDEBAR_TOP - 4 {
                return Ok(());
            }
            let tab = SettingsTab::ALL.get(((y - (SETTINGS_SIDEBAR_TOP - 4)) / SETTINGS_SIDEBAR_STRIDE) as usize).copied();
            if let Some(tab) = tab {
                self.settings.tab = tab;
                self.settings.list = Default::default();
                self.settings.scroll = 0;
                self.settings.display_dropdown_open = false;
                if tab == SettingsTab::Display {
                    self.refresh_outputs();
                    self.read_selected_brightness();
                }
                if tab == SettingsTab::Network {
                    self.ensure_wifi_refresh_started(false);
                }
                // Draw the tab shell immediately from cached data; heavy
                // content loads in the background and fills in when ready.
                self.request_settings_data(tab);
                self.redraw_settings()?;
                self.redraw_topbar()?;
            }
            return Ok(());
        }

        match self.settings.tab {
            SettingsTab::Multitask => self.handle_multitask_click(x, y)?,
            SettingsTab::Display => self.handle_display_click(x, y)?,
            SettingsTab::Power => self.handle_power_click(x, y)?,
            SettingsTab::Wallpaper => self.handle_wallpaper_click(y)?,
            SettingsTab::Audio => self.handle_audio_click(x, y)?,
            SettingsTab::Bluetooth if y >= 224 && y <= 300 => {
                self.spawn_first_available(&["blueman-manager", "bluetoothctl"], &[]);
            }
            SettingsTab::Apps => self.handle_apps_click(x, y)?,
            SettingsTab::Shortcuts => self.handle_shortcuts_click(x, y)?,
            SettingsTab::Network => self.handle_network_click(x, y)?,
            SettingsTab::Bluetooth | SettingsTab::Startup => {}
            SettingsTab::About => {}
        }
        Ok(())
    }

    pub(crate) fn handle_settings_scroll(&mut self, button: u8, x: i32, y: i32) -> AnyResult<()> {
        if x < SIDEBAR_WIDTH {
            return self.scroll_sidebar(if button == 4 { -SETTINGS_SIDEBAR_STRIDE } else { SETTINGS_SIDEBAR_STRIDE });
        }
        let steps = if self.browse_list() || self.settings.tab == SettingsTab::Power {
            2
        } else if matches!(self.settings.tab, SettingsTab::Shortcuts | SettingsTab::About) {
            36
        } else {
            1
        };
        self.scroll_settings_steps(if button == 4 { -steps } else { steps }, x, y)
    }

    /// How far the tab icons can scroll when the window is too low for all.
    pub(crate) fn sidebar_scroll_max(&self) -> i32 {
        let tabs = SettingsTab::ALL.len() as i32;
        (SETTINGS_SIDEBAR_TOP + tabs * SETTINGS_SIDEBAR_STRIDE + 6 - i32::from(self.settings_geometry().3)).max(0)
    }

    /// Scrolls the tab icons just enough to show the open tab's.
    pub(crate) fn show_active_tab_icon(&mut self) {
        let at = SettingsTab::ALL.iter().position(|&tab| tab == self.settings.tab).unwrap_or(0) as i32 * SETTINGS_SIDEBAR_STRIDE;
        let lowest = SETTINGS_SIDEBAR_TOP + SETTINGS_SIDEBAR_STRIDE + 6 - i32::from(self.settings_geometry().3);
        self.settings.sidebar_scroll = self.settings.sidebar_scroll.max(at + lowest).min(at).clamp(0, self.sidebar_scroll_max());
    }

    fn scroll_sidebar(&mut self, by: i32) -> AnyResult<()> {
        let max = self.sidebar_scroll_max();
        let old = self.settings.sidebar_scroll.min(max);
        self.settings.sidebar_scroll = (old + by).clamp(0, max);
        if self.settings.sidebar_scroll != old { self.redraw_settings()?; }
        Ok(())
    }

    /// Pixels per scroll step where a finger at (x, y) can drag the current
    /// tab's content; `None` over controls and fixed areas.
    pub(crate) fn settings_pan_unit(&self, x: i32, y: i32) -> Option<i32> {
        let (_, _, w, _) = self.settings_geometry();
        if x < SIDEBAR_WIDTH {
            return (self.sidebar_scroll_max() > 0).then_some(1);
        }
        if x < SIDEBAR_WIDTH + 24 || x >= i32::from(w) - 24 - 17 {
            return None;
        }
        if self.browse_list() {
            let view = self.list_view();
            return (y >= view.top).then_some(view.step);
        }
        match self.settings.tab {
            SettingsTab::Wallpaper => (y >= 88).then_some(WALLPAPER_ROW_H),
            SettingsTab::Power => (y >= self.power_view().top).then_some(self.power_view().step),
            SettingsTab::Apps => (y >= 170).then_some(29),
            SettingsTab::Shortcuts => (y >= crate::input_settings::CONTENT_TOP && !self.input_slider_at(x, y)).then_some(1),
            SettingsTab::About => (y >= 88).then_some(1),
            SettingsTab::Network if self.wifi_list_contains(x, y) => Some(self.wifi_layout().list.step),
            SettingsTab::Network => (y >= 88).then_some(24),
            _ => None,
        }
    }

    /// Scrolls by whole steps (rows, or pixels on free-scrolling tabs).
    pub(crate) fn scroll_settings_steps(&mut self, steps: i32, x: i32, y: i32) -> AnyResult<()> {
        if x < SIDEBAR_WIDTH { return self.scroll_sidebar(steps); }
        if self.browse_list() { return self.scroll_settings_list(steps); }
        if self.settings.tab == SettingsTab::Network && self.wifi_list_contains(x, y) {
            return self.scroll_wifi_list(steps);
        }
        let max_scroll = match self.settings.tab {
            SettingsTab::Network => {
                let lines = self
                    .settings_cache
                    .network_details
                    .as_ref()
                    .map(Vec::len)
                    .unwrap_or(0);
                (lines.saturating_sub(self.wifi_layout().status_rows) * 24) as i32
            }
            SettingsTab::Startup => 0,
            SettingsTab::About => 180,
            SettingsTab::Shortcuts => self.keyboard_scroll_max(),
            SettingsTab::Multitask => 0,
            SettingsTab::Audio => 0,
            SettingsTab::Wallpaper => self.wallpaper_scroll_max(),
            SettingsTab::Apps => self
                .available_apps(self.settings.app_kind)
                .len()
                .saturating_sub(6)
                .saturating_mul(29) as i32,
            SettingsTab::Display => 0,
            SettingsTab::Power => self.power_view().max_offset(self.power_rows().len()) as i32,
            SettingsTab::Bluetooth => 0,
        };
        let old_scroll = self.settings.scroll;
        let step = match self.settings.tab {
            SettingsTab::Apps => 29,
            SettingsTab::Network => 24,
            _ => 1,
        };
        self.settings.scroll = (self.settings.scroll + steps * step).clamp(0, max_scroll);
        if self.settings.scroll == old_scroll {
            return Ok(());
        }
        if self.settings.tab == SettingsTab::Shortcuts { self.settings.list.reveal_y = None; }
        self.redraw_settings()?;
        Ok(())
    }

    fn wifi_list_contains(&self, x: i32, y: i32) -> bool {
        let sx = SIDEBAR_WIDTH + 24;
        let card_w = i32::from(self.settings_geometry().2) - sx - 24;
        !self.settings.wifi_disconnect_confirm && x >= sx && x <= sx + card_w && y >= self.wifi_layout().card_y
    }

    fn scroll_wifi_list(&mut self, rows: i32) -> AnyResult<()> {
        let max_scroll = self.wifi_layout().list.max_offset(self.settings.wifi_networks.len());
        let scroll = self.settings.wifi_scroll.saturating_add_signed(rows as isize).min(max_scroll);
        if scroll != self.settings.wifi_scroll {
            self.settings.wifi_scroll = scroll;
            self.redraw_settings()?;
        }
        Ok(())
    }

    fn open_display_choices(&mut self, kind: DisplaySelector) -> AnyResult<()> {
        self.settings.display_selector = kind;
        self.settings.display_cursor = match kind {
            DisplaySelector::Resolution if self.display_modes.is_empty() => return self.redraw_settings(),
            DisplaySelector::Resolution => self.settings.selected_mode,
            DisplaySelector::Scale => GDK_SCALE_CHOICES.iter().position(|&s| s == crate::scale::gdk_scale()).unwrap_or(0),
            DisplaySelector::Rotation => ROTATION_CHOICES.iter().position(|&(r, _)| r == rotation_mode()).unwrap_or(0),
        };
        self.settings.display_dropdown_open = true;
        self.conn.set_input_focus(InputFocus::POINTER_ROOT, self.ui.settings, CURRENT_TIME)?;
        self.redraw_settings()
    }

    fn apply_display_choice(&mut self, kind: DisplaySelector, idx: usize) -> AnyResult<()> {
        match kind {
            DisplaySelector::Resolution => {
                if self.display_modes.get(idx).is_some_and(|mode| !mode.current) {
                    self.apply_output_mode(idx, self.current_external_layout());
                }
            }
            DisplaySelector::Scale => {
                let scale = GDK_SCALE_CHOICES[idx];
                if scale != crate::scale::gdk_scale() {
                    self.settings.gdk_scale = scale;
                    save_app_commands(&self.settings)?;
                    let value = scale.to_string();
                    self.restart_in_place_with(&[("GDK_SCALE", value.as_str())]);
                }
            }
            DisplaySelector::Rotation => {
                let (mode, label) = ROTATION_CHOICES[idx];
                self.settings.display_status = Some(match set_rotation_mode(mode) {
                    Ok(()) if mode == RotationMode::Auto && !accelerometer_available() => "Auto on, sensor unavailable this boot".into(),
                    Ok(()) if mode == RotationMode::Auto => "Auto rotate on".into(),
                    Ok(()) if mode == RotationMode::Normal => "Rotation off: upright".into(),
                    Ok(()) => format!("Rotation locked at {label}"),
                    Err(err) => err,
                });
            }
        }
        Ok(())
    }

    pub(crate) fn display_selector_key(&mut self, key: u32) -> AnyResult<bool> {
        if self.settings.tab != SettingsTab::Display || self.browse_list() { return Ok(false); }
        let kind = self.settings.display_selector;
        if !self.settings.display_dropdown_open {
            if matches!(key, 0xff09 | 0xfe20) {
                let position = DisplaySelector::ALL.iter().position(|&s| s == kind).unwrap_or(0);
                self.settings.display_selector = if self.settings.display_key_focus {
                    DisplaySelector::ALL[(position + if key == 0xfe20 { 2 } else { 1 }) % 3]
                } else { DisplaySelector::Resolution };
                self.settings.display_key_focus = true;
            } else if self.settings.display_key_focus && matches!(key, 0xff0d | 0x20 | 0xff54) {
                self.open_display_choices(kind)?;
                return Ok(true);
            } else { return Ok(false); }
        } else {
            let menu = self.display_menu(&DisplayLayout::new(i32::from(self.settings_geometry().2)));
            let last = menu.total.saturating_sub(1);
            match key {
                0xff1b | 0xff09 | 0xfe20 => self.settings.display_dropdown_open = false,
                0xff50 => self.settings.display_cursor = 0,
                0xff57 => self.settings.display_cursor = last,
                0xff52 => self.settings.display_cursor = self.settings.display_cursor.saturating_sub(1),
                0xff54 => self.settings.display_cursor = (self.settings.display_cursor + 1).min(last),
                0xff55 => self.settings.display_cursor = self.settings.display_cursor.saturating_sub(menu.page_size),
                0xff56 => self.settings.display_cursor = (self.settings.display_cursor + menu.page_size).min(last),
                0xff0d | 0x20 => {
                    self.settings.display_dropdown_open = false;
                    if menu.total > 0 { self.apply_display_choice(kind, self.settings.display_cursor.min(last))?; }
                }
                _ => return Ok(true),
            }
            self.settings.display_key_focus = true;
        }
        self.redraw_settings()?;
        Ok(true)
    }

    pub(crate) fn handle_display_click(&mut self, x: i32, y: i32) -> AnyResult<()> {
        let width = i32::from(self.settings_geometry().2);
        let l = DisplayLayout::new(width);
        if self.settings.display_dropdown_open {
            let menu = self.display_menu(&l);
            let row = (l.dd_x..l.dd_x + l.dd_w).contains(&x).then(|| menu.hit(y)).flatten();
            if menu.paged && row == Some(menu.count) {
                self.settings.display_cursor = if x < l.dd_x + l.dd_w / 2 {
                    menu.first.saturating_sub(menu.page_size)
                } else { (menu.first + menu.page_size).min(menu.total - 1) };
            } else {
                self.settings.display_dropdown_open = false;
                if let Some(row) = row.filter(|&row| row < menu.count) {
                    self.apply_display_choice(self.settings.display_selector, menu.first + row)?;
                }
            }
            return self.redraw_settings();
        }
        self.settings.display_key_focus = false;
        if (117..=151).contains(&y) {
            let sx = SIDEBAR_WIDTH + 24;
            if x >= sx && x <= sx + l.output_w() && self.outputs.len() > 1 {
                let index = self.outputs.iter().position(|o| Some(o.name.as_str()) == self.current_display_output()).unwrap_or(0);
                self.select_output(Some(self.outputs[(index + 1) % self.outputs.len()].name.clone()));
                self.read_selected_brightness();
                self.settings.display_status = None;
            } else if self.current_external_layout().is_some() {
                for (i, layout) in [(0, crate::outputs::Layout::Extend), (1, crate::outputs::Layout::Mirror)] {
                    let (bx, bw) = l.layout_button(i);
                    if (bx..=bx + bw).contains(&x) { self.change_output_layout(layout); break; }
                }
            }
            self.redraw_settings()?;
            return Ok(());
        }
        for kind in DisplaySelector::ALL {
            if point_in_rect(x, y, l.dd_x, kind.y(), l.dd_w, SELECT_H) {
                return self.open_display_choices(kind);
            }
        }
        if (l.refresh_y - 6..=l.refresh_y + 26).contains(&y) && x >= l.switch_x - 4 && x <= l.switch_x + 44 {
            self.set_compositor_enabled(!self.settings.compositor_enabled)?;
            self.redraw_settings()?;
            return Ok(());
        }
        let in_bright_row = (l.bar_y - 10..=l.bar_y + 22).contains(&y);
        let plus_hit = in_bright_row && x >= l.bright_plus_x - 6 && x <= l.bright_plus_x + 34;
        if plus_hit
            || (in_bright_row && x >= l.bar_x - 6 && x <= l.bar_x + l.bar_w + 6)
        {
            let percent = if plus_hit {
                // Step up to the next multiple of 10.
                ((self.settings.brightness_percent / 10 + 1) * 10).min(100)
            } else {
                (10 + ((x - l.bar_x).clamp(0, l.bar_w) * 90) / l.bar_w).clamp(10, 100) as u8
            };
            self.queue_brightness(percent);
            self.redraw_settings()?;
            return Ok(());
        }
        let (track_x, track_w) = l.sleep_slider();
        if (l.sleep_slider_y - 14..=l.sleep_slider_y + 14).contains(&y)
            && (track_x - 12..=track_x + track_w + 12).contains(&x)
        {
            self.settings.sleep_slider_dragging = true;
            return self.set_sleep_from_slider(x);
        }
        if (l.sleep_y - 2..=l.sleep_y + 30).contains(&y) {
            let secs = self.settings.sleep_after_secs;
            let next = if (l.minus_x - 4..=l.minus_x + 32).contains(&x) {
                secs.saturating_sub(60)
            } else if (l.plus_x - 4..=l.plus_x + 32).contains(&x) {
                (secs + 60).min(SLEEP_AFTER_MAX_SECS)
            } else {
                return Ok(());
            };
            self.settings.sleep_after_secs = next;
            self.apply_sleep_timeout();
            save_app_commands(&self.settings)?;
            self.redraw_settings()?;
        }
        Ok(())
    }

    fn set_sleep_from_slider(&mut self, x: i32) -> AnyResult<()> {
        let (left, width) = DisplayLayout::new(i32::from(self.settings_geometry().2)).sleep_slider();
        self.settings.sleep_after_secs = sleep_minutes_from_slider(x, left, width) * 60;
        self.redraw_settings()
    }

    /// Follows the held "Sleep after" slider; releasing it saves and applies.
    pub(crate) fn update_sleep_slider(&mut self, root_x: i16, down: bool) -> AnyResult<()> {
        if down {
            return self.set_sleep_from_slider(i32::from(root_x) - i32::from(self.settings_geometry().0));
        }
        self.settings.sleep_slider_dragging = false;
        self.apply_sleep_timeout();
        save_app_commands(&self.settings)?;
        self.redraw_settings()
    }

    pub(crate) fn handle_audio_click(&mut self, x: i32, y: i32) -> AnyResult<()> {
        let sx = SIDEBAR_WIDTH + 24;
        let bar_x = sx + 16;
        let bar_w = 230;
        if x >= bar_x && x <= bar_x + bar_w && (132..=162).contains(&y) {
            let percent = (((x - bar_x) * 100) / bar_w).clamp(0, 100) as u8;
            self.queue_volume(percent);
            self.redraw_settings()?;
        }
        let card_w = i32::from(self.settings_geometry().2) - sx - 24;
        if x >= sx + 12 && x <= sx + card_w - 12 {
            let outputs = self
                .settings_cache
                .audio_outputs
                .clone()
                .unwrap_or_default();
            let inputs = self
                .settings_cache
                .audio_inputs
                .clone()
                .unwrap_or_default();
            for (idx, dev) in outputs.iter().take(3).enumerate() {
                let row_y = 260 + idx as i32 * 30;
                if y >= row_y - 3 && y <= row_y + 21 {
                    self.queue_audio_device(AudioDeviceKind::Output, dev);
                    self.redraw_settings()?;
                    return Ok(());
                }
            }
            for (idx, dev) in inputs.iter().take(2).enumerate() {
                let row_y = 432 + idx as i32 * 30;
                if y >= row_y - 3 && y <= row_y + 21 {
                    self.queue_audio_device(AudioDeviceKind::Input, dev);
                    self.redraw_settings()?;
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    pub(crate) fn handle_network_click(&mut self, x: i32, y: i32) -> AnyResult<()> {
        let g = self.wifi_layout();
        let sx = SIDEBAR_WIDTH + 24;
        let card_w = i32::from(self.settings_geometry().2) - sx - 24;

        if self.network_restart_button_hit(x, y) {
            if self.net_restart_rx.is_none() {
                self.show_command_confirm(crate::session_actions::SessionAction::NetworkRestart)?;
            }
            return Ok(());
        }

        // Clicks on the Refresh text button next to Wi-Fi title
        if (g.card_y + 15..=g.card_y + 39).contains(&y) && x >= sx + 75 && x <= sx + 133 {
            self.settings.wifi_disconnect_confirm = false;
            self.start_wifi_refresh(true);
            self.redraw_settings()?;
            return Ok(());
        }

        // Clicks on the Disconnect text button next to Wi-Fi title
        if (g.card_y + 15..=g.card_y + 39).contains(&y) && x >= sx + 141 && x <= sx + 219 {
            if self
                .settings
                .wifi_connected
                .as_ref()
                .is_some_and(Option::is_some)
            {
                self.settings.wifi_disconnect_confirm = true;
                self.settings.wifi_password_editing = false;
                self.redraw_settings()?;
                return Ok(());
            }
        }

        // Clicks on the new On/Off toggle switch next to Wi-Fi title
        if (g.card_y + 15..=g.card_y + 39).contains(&y) && x >= sx + 227 && x <= sx + 267 {
            let current_enabled = self.settings.wifi_radio_enabled.unwrap_or(true);
            if let Err(e) = set_wifi_radio_enabled(!current_enabled) {
                self.settings.wifi_status = Some(format!("Error setting Wi-Fi radio: {e}"));
            } else {
                self.settings.wifi_status = Some(format!(
                    "Wi-Fi turned {}",
                    if !current_enabled { "on" } else { "off" }
                ));
                self.settings.wifi_radio_enabled = Some(!current_enabled);
                if !current_enabled {
                    self.start_wifi_refresh(true);
                } else {
                    self.wifi_refresh_rx = None;
                    self.settings.wifi_networks.clear();
                    self.settings.wifi_scroll = 0;
                    self.settings.wifi_selected = None;
                    self.settings.wifi_connected = Some(None);
                }
            }
            self.redraw_settings()?;
            return Ok(());
        }

        if self.settings.wifi_disconnect_confirm {
            let list_start_y = g.list.top + 4;
            if y >= list_start_y + 8
                && y <= list_start_y + 36
                && x >= sx + card_w - 194
                && x <= sx + card_w - 118
            {
                self.settings.wifi_disconnect_confirm = false;
                self.redraw_settings()?;
                return Ok(());
            }
            if y >= list_start_y + 8
                && y <= list_start_y + 36
                && x >= sx + card_w - 108
                && x <= sx + card_w - 20
            {
                self.disconnect_wifi()?;
                return Ok(());
            }
            self.settings.wifi_disconnect_confirm = false;
            self.redraw_settings()?;
            return Ok(());
        }

        let count = self.settings.wifi_networks.len();
        if (sx + card_w - 16..sx + card_w).contains(&x)
            && (g.list.top..g.list.top + g.list.step * g.list.rows as i32).contains(&y) {
            self.settings.wifi_scroll = g.list.rail_offset(count, y);
            return self.redraw_settings();
        }
        if (sx + 12..sx + card_w - 16).contains(&x) {
            if let Some(index) = g.list.hit(self.settings.wifi_scroll, count, y) {
                let ssid = self.settings.wifi_networks[index].ssid.clone();
                return self.select_network_row(&ssid);
            }
        }

        if self.settings.wifi_selected.is_some() {
            let input_x = sx + 16;
            let button_w = 34; // Updated button_w to 34
            let gap = 12;
            let input_w = (card_w - 32 - button_w - gap).max(132);
            let input_y = g.password_y;
            let inside_input =
                y >= input_y && y <= input_y + 34 && x >= input_x && x <= input_x + input_w;
            let button_x = input_x + input_w + gap;
            let inside_button =
                y >= input_y && y <= input_y + 34 && x >= button_x && x <= button_x + button_w;

            if inside_input {
                self.settings.wifi_password_editing = true;
                self.conn.set_input_focus(
                    InputFocus::POINTER_ROOT,
                    self.ui.settings,
                    CURRENT_TIME,
                )?;
                self.redraw_settings()?;
            } else if inside_button {
                self.connect_selected_wifi()?;
            } else if self.settings.wifi_password_editing {
                self.settings.wifi_password_editing = false;
                self.conn
                    .set_input_focus(InputFocus::POINTER_ROOT, self.root, CURRENT_TIME)?;
                self.redraw_settings()?;
            }
        }
        Ok(())
    }

    pub(crate) fn handle_power_click(&mut self, x: i32, y: i32) -> AnyResult<()> {
        let width = i32::from(self.settings_geometry().2);
        let view = self.power_view();
        if let Some(offset) = power_rail_target(width, view, self.power_rows().len(), x, y) {
            self.settings.scroll = offset as i32;
            return self.redraw_settings();
        }
        let switch_x = width - 78;
        if y >= 98 && y <= 122 && x >= switch_x && x <= switch_x + 40 {
            self.settings.auto_power_saver_enabled = !self.settings.auto_power_saver_enabled;
            self.settings.auto_power_saver_editing = false;
            self.pending_auto_power_saver_apply = None;
            self.last_pointer_activity = Instant::now();
            self.last_pointer_pos = None;
            if self.settings.auto_power_saver_enabled && self.settings.auto_power_saver_minutes == 0
            {
                self.settings.auto_power_saver_minutes = 50;
                self.settings.auto_power_saver_input = "50".to_string();
            }
            if self.settings.auto_power_saver_enabled && self.settings.auto_power_saver_minutes > 0
            {
                touch_notidle_marker()?;
                self.set_power_mode(PowerMode::Performance)?;
            }
            save_app_commands(&self.settings)?;
            self.update_power_saver_controller();
            self.redraw_settings()?;
            return Ok(());
        }
        let sx = SIDEBAR_WIDTH + 24;
        let input_x = sx + 16;
        if y >= 132 && y <= 162 && x >= input_x && x <= input_x + 118 {
            self.settings.auto_power_saver_editing = true;
            self.settings.auto_power_saver_input.clear();
            self.conn
                .set_input_focus(InputFocus::POINTER_ROOT, self.ui.settings, CURRENT_TIME)?;
            self.redraw_settings()?;
            return Ok(());
        }
        let slider_left = input_x;
        let slider_right = width - 40;
        if y >= 168 && y <= 196 && x >= slider_left - 8 && x <= slider_right + 8 {
            self.settings.auto_power_saver_slider_dragging = true;
            self.settings.auto_power_saver_editing = false;
            self.set_auto_power_saver_from_slider(x)?;
            return Ok(());
        }
        let modes = [
            PowerMode::Saver,
            PowerMode::Balanced,
            PowerMode::Performance,
        ];
        for (idx, mode) in modes.iter().enumerate() {
            let row_y = 228 + idx as i32 * 22;
            if y >= row_y - 7 && y <= row_y + 18 {
                self.settings.auto_power_saver_editing = false;
                self.pending_auto_power_saver_apply = None;
                self.set_power_mode(*mode)?;
                self.redraw_settings()?;
                return Ok(());
            }
        }
        Ok(())
    }

    pub(crate) fn set_auto_power_saver_from_slider(&mut self, x: i32) -> AnyResult<()> {
        let width = i32::from(self.settings_geometry().2);
        let slider_left = SIDEBAR_WIDTH + 40;
        let slider_width = width - 40 - slider_left;
        let minutes = auto_power_saver_minutes_from_slider(x, slider_left, slider_width);
        if minutes != self.settings.auto_power_saver_minutes {
            self.settings.auto_power_saver_minutes = minutes;
            self.settings.auto_power_saver_input = minutes.to_string();
            self.pending_auto_power_saver_apply = Some(Instant::now() + Duration::from_secs(3));
        }
        self.redraw_settings()?;
        Ok(())
    }

    pub(crate) fn handle_wallpaper_click(&mut self, y: i32) -> AnyResult<()> {
        let Some(idx) = self.wallpaper_at(y).filter(|&idx| idx != self.wallpaper_index) else {
            return Ok(());
        };
        self.show_wallpaper(idx)?;
        self.settings.wallpaper_index = idx;
        save_app_commands(&self.settings)
    }

    /// Switches the desktop to `WALLPAPERS[idx]` and redraws.
    pub(crate) fn show_wallpaper(&mut self, idx: usize) -> AnyResult<()> {
        if idx >= WALLPAPERS.len() || idx == self.wallpaper_index {
            return Ok(());
        }
        self.wallpaper_index = idx;
        if self.wallpaper_cache[idx].is_none() {
            // Keep only the previous and current wallpaper, sharing the active pixels.
            for (cached_index, cached) in self.wallpaper_cache.iter_mut().enumerate() {
                if cached_index != idx && cached.as_ref().is_some_and(|pixels| !std::sync::Arc::ptr_eq(pixels, &self.wallpaper_pixels)) {
                    *cached = None;
                }
            }
            self.wallpaper_cache[idx] = Some(std::sync::Arc::new(render_wallpaper_pixels(
                WALLPAPERS[idx].bytes,
                self.screen_width,
                self.screen_height,
            )?));
        }
        if let Some(pixels) = self.wallpaper_cache[idx].as_ref() {
            self.wallpaper_pixels.clone_from(pixels);
        }
        self.redraw_everything()
    }

    pub(crate) fn handle_apps_click(&mut self, x: i32, y: i32) -> AnyResult<()> {
        let sx = SIDEBAR_WIDTH + 24;
        let card_w = i32::from(self.settings_geometry().2) - sx - 24;
        if x < sx || x > sx + card_w {
            return Ok(());
        }
        let kinds = [
            DefaultAppKind::Terminal,
            DefaultAppKind::Browser,
            DefaultAppKind::Photo,
            DefaultAppKind::Video,
        ];
        if (84..=118).contains(&y) {
            let item_w = (card_w - 6) / 4;
            let idx = ((x - sx) / item_w).clamp(0, 3) as usize;
            if let Some(kind) = kinds.get(idx) {
                self.settings.app_kind = *kind;
                self.settings.scroll = 0;
                self.settings.terminal_editing = false;
                self.settings.app_status = None;
                self.redraw_settings()?;
            }
            return Ok(());
        }
        let apps = self.available_apps(self.settings.app_kind).to_vec();
        let start = (self.settings.scroll / 29).max(0) as usize;
        for (idx, app) in apps.iter().skip(start).take(6).enumerate() {
            let row_y = 180 + idx as i32 * 29;
            if y >= row_y - 5 && y <= row_y + 19 {
                self.set_selected_app_command(self.settings.app_kind, app.command.clone());
                save_app_commands(&self.settings)?;
                if self.settings.app_kind == DefaultAppKind::Terminal {
                    self.test_terminal_launch(&app.command, &app.name);
                } else {
                    self.settings.app_status = Some(format!("{} set as default.", app.name));
                }
                self.settings.terminal_editing = false;
                self.redraw_settings()?;
                return Ok(());
            }
        }
        if self.settings.app_kind == DefaultAppKind::Terminal && (426..=458).contains(&y) {
            self.settings.terminal_command.clear();
            self.settings.terminal_editing = true;
            self.settings.app_status = None;
            self.conn
                .set_input_focus(InputFocus::POINTER_ROOT, self.ui.settings, CURRENT_TIME)?;
            self.redraw_settings()?;
        }
        Ok(())
    }

}

/// Index into `multitask_icon_items` of the switch row under (x, y), if any.
fn multitask_icon_at(x: i32, y: i32, width: i32) -> Option<usize> {
    let left = SIDEBAR_WIDTH + 24 + 16;
    let col_w = (width - SIDEBAR_WIDTH - 24 - 24 - 32) / 2;
    if x < left || x >= left + 2 * col_w {
        return None;
    }
    if y < MULTITASK_ROW_Y || y >= MULTITASK_ROW_Y + 4 * MULTITASK_ROW_H {
        return None;
    }
    let col = (x - left) / col_w;
    let row = (y - MULTITASK_ROW_Y) / MULTITASK_ROW_H;
    let index = (row * 2 + col) as usize;
    (index < 7).then_some(index)
}
