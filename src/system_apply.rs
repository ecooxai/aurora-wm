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
use crate::layout::*;
use crate::draw_helpers::*;
use crate::pixels::*;
use crate::system::*;
use crate::textutil::*;
use crate::procutil::*;
use crate::files::*;

impl Aurora {
    pub(crate) fn refresh_outputs(&mut self) {
        if self.settings_data_pending & settings_pending::DISPLAYS != 0 {
            self.refresh_outputs_at = Some(Instant::now() + Duration::from_millis(200));
            return;
        }
        self.start_output_worker(None);
    }

    fn start_output_worker(&mut self, change: Option<(String, DisplayMode, Option<crate::outputs::Layout>)>) {
        self.settings_data_pending |= settings_pending::DISPLAYS;
        let display = self.display.clone();
        let brightness_version = self.brightness_writes.version();
        let tx = self.settings_data_tx.clone();
        thread::spawn(move || {
            let status = change.map(|(name, mode, layout)| {
                match crate::outputs::apply(&display, &name, &mode, layout) {
                    Ok(()) => format!("{name} · {}", mode.label()),
                    Err(error) => error,
                }
            });
            let outputs = crate::outputs::query(&display);
            let _ = tx.send(SettingsData::Displays { outputs, status, brightness_version });
        });
    }

    pub(crate) fn accept_outputs(&mut self, result: Result<Vec<crate::outputs::Output>, String>, status: Option<String>, brightness_version: u64) {
        let fresh_level = self.brightness_writes.version() == brightness_version && !self.brightness_writes.busy();
        self.settings_data_pending &= !settings_pending::DISPLAYS;
        if let Some(status) = status { self.settings.display_status = Some(status); }
        if let Some(delay) = output_query_retry(&mut self.output_failures, result.is_ok()) {
            self.refresh_outputs_at = Some(Instant::now() + delay);
        }
        match result {
            Ok(outputs) => {
                self.outputs = outputs;
                let name = self.output_name.as_deref()
                    .and_then(|name| self.outputs.iter().find(|o| o.name == name))
                    .or_else(|| crate::outputs::main_output(&self.outputs))
                    .or_else(|| self.outputs.first())
                    .map(|o| o.name.clone());
                self.select_output(name);
                if fresh_level { self.read_selected_brightness(); }
                if self.screen_asleep || self.sleeping_panel.pending() { self.keep_backlight_awake(); }
            }
            Err(error) => {
                // Previous connector data is unsafe for panel writes after a failed query.
                self.outputs.clear();
                self.select_output(None);
                self.settings.display_status = Some(error);
            }
        }
        if let Some(change) = self.queued_output.take() {
            self.start_output_worker(Some(change));
        }
    }

    pub(crate) fn select_output(&mut self, name: Option<String>) {
        self.display_modes = name.as_deref()
            .and_then(|name| self.outputs.iter().find(|o| o.name == name))
            .map(|o| o.modes.clone()).unwrap_or_default();
        self.settings.selected_mode = self.display_modes.iter().position(|m| m.current).unwrap_or(0);
        if self.output_name != name { self.brightness_writes.invalidate(); }
        self.output_name = name;
        if self.settings.display_dropdown_open && self.settings.display_selector == DisplaySelector::Resolution {
            self.settings.display_cursor = self.settings.display_cursor.min(self.display_modes.len().saturating_sub(1));
            if self.display_modes.is_empty() { self.settings.display_dropdown_open = false; }
        }
    }

    pub(crate) fn current_external_layout(&self) -> Option<crate::outputs::Layout> {
        let name = self.current_display_output()?;
        let main = crate::outputs::main_output(&self.outputs)?;
        (main.name != name).then(|| crate::outputs::layout(&self.outputs, name)
            .unwrap_or(crate::outputs::Layout::Extend))
    }

    pub(crate) fn change_output_layout(&mut self, layout: crate::outputs::Layout) {
        let mut index = self.settings.selected_mode;
        if self.display_modes.is_empty() {
            self.settings.display_status = Some("This output reported no available modes.".into());
            return;
        }
        if layout == crate::outputs::Layout::Mirror {
            let Some(main) = crate::outputs::main_output(&self.outputs) else { return };
            let common = |m: &DisplayMode| crate::outputs::can_mirror(main, m);
            if !self.display_modes.get(index).is_some_and(common) {
                let preferred = main.modes.iter().find(|m| m.current)
                    .and_then(|m| self.display_modes.iter().position(|o| (o.width, o.height) == (m.width, m.height) && common(o)));
                let Some(found) = preferred.or_else(|| self.display_modes.iter().position(common)) else {
                    self.settings.display_status = Some(format!("No common resolution with {}. Choose Extend to use both displays.", main.name));
                    return;
                };
                index = found;
            }
        }
        self.apply_output_mode(index, Some(layout));
    }

    pub(crate) fn subscribe_output_changes(&self) {
        use x11rb::protocol::randr::{ConnectionExt as _, NotifyMask};
        if let Ok(cookie) = self.conn.randr_select_input(self.root, NotifyMask::OUTPUT_CHANGE
            | NotifyMask::CRTC_CHANGE | NotifyMask::SCREEN_CHANGE | NotifyMask::OUTPUT_PROPERTY) {
            let _ = cookie.check();
        }
    }

    pub(crate) fn apply_output_mode(&mut self, idx: usize, layout: Option<crate::outputs::Layout>) {
        let Some(name) = self.output_name.clone() else { return };
        let Some(mode) = self.display_modes.get(idx).cloned() else { return };
        self.settings.display_status = Some(format!("Applying settings for {name}…"));
        let change = (name, mode, layout);
        if self.settings_data_pending & settings_pending::DISPLAYS == 0 {
            self.start_output_worker(Some(change));
        } else {
            self.queued_output = Some(change);
        }
    }

    pub(crate) fn current_display_output(&self) -> Option<&str> {
        self.output_name.as_deref()
    }

    pub(crate) fn panel_path(&self) -> Option<PathBuf> {
        self.panel_seat.as_ref()?.backlight(&self.outputs)
    }

    pub(crate) fn read_selected_brightness(&mut self) {
        if self.brightness_writes.busy() || self.sleeping_panel.pending() || self.screen_asleep { return; }
        let Some(name) = self.current_display_output() else { return };
        let hardware = crate::panel::internal(name).then(|| self.panel_path()).flatten();
        let percent = if let Some(path) = hardware {
            crate::panel::percent_from_level(&path)
        } else {
            self.outputs.iter().find(|o| o.name == name).and_then(|o| o.brightness)
        };
        if let Some(percent) = percent {
            self.settings.brightness_percent = percent;
        }
    }

    pub(crate) fn apply_sleep_timeout(&self) {
        // Blanking mode: the server paints the screen black when the timer
        // fires (no DPMS on apple-adbe); the backlight follows via
        // ScreensaverNotify. Cycle 0 = no periodic pattern change.
        // Periods past the protocol's limit are timed by the WM instead
        // (sleep_after_long_idle), with the server timer off.
        let _ = self.conn.set_screen_saver(
            i16::try_from(self.settings.sleep_after_secs).unwrap_or(0),
            0,
            Blanking::PREFERRED,
            Exposures::NOT_ALLOWED,
        );
        let _ = self.conn.flush();
    }

    /// Blanks the screen after a period longer than the X timer can hold.
    pub(crate) fn sleep_after_long_idle(&self) {
        let secs = self.settings.sleep_after_secs;
        if self.screen_asleep || i16::try_from(secs).is_ok() {
            return;
        }
        let idle = self.conn.screensaver_query_info(self.root).ok().and_then(|cookie| cookie.reply().ok());
        if idle.is_some_and(|info| info.ms_since_user_input / 1000 >= secs) {
            let _ = self.conn.force_screen_saver(ScreenSaver::ACTIVE);
            let _ = self.conn.flush();
        }
    }

    /// Native (physical) root size, independent of the UI scale.
    pub(crate) fn native_screen_size(&self) -> (u16, u16) {
        // Raw (unscaled) root geometry: follows rotation, unlike the setup.
        match self.conn.0.get_geometry(self.root).ok().and_then(|c| c.reply().ok()) {
            Some(g) => (g.width, g.height),
            None => {
                let s = &self.conn.setup().roots[0];
                (s.width_in_pixels, s.height_in_pixels)
            }
        }
    }

    /// Re-exec aurora-wm on the same X server (after a scale change, or
    /// `aurora-wm --restart-wm`): client windows survive and are re-adopted.
    pub(crate) fn restart_in_place(&mut self) {
        self.restart_in_place_with(&[]);
    }

    /// Like `restart_in_place`, with extra environment for the new instance.
    pub(crate) fn restart_in_place_with(&mut self, env: &[(&str, &str)]) {
        use std::os::unix::process::CommandExt;
        let _ = self.conn.flush();
        // A binary replaced in place (mv over it) leaves /proc/self/exe ending in " (deleted)".
        // The replacement sits at the original path, so strip the suffix.
        let exe = std::env::current_exe()
            .ok()
            .and_then(|path| restart_executable(&path))
            .unwrap_or_else(|| "/usr/local/bin/aurora-wm".into());
        let args: Vec<String> = std::env::args().skip(1).collect();
        let err = Command::new(exe).args(args).envs(env.iter().copied()).exec();
        eprintln!("aurora-wm: restart failed: {err}");
    }

    pub(crate) fn set_screen_asleep(&mut self, asleep: bool) {
        if self.screen_asleep == asleep { return; }
        self.screen_asleep = asleep;
        self.brightness_writes.invalidate();
        if self.outputs.is_empty() && self.settings_data_pending & settings_pending::DISPLAYS == 0 {
            self.refresh_outputs_at = Some(Instant::now());
        }
        if asleep { self.show_sleep_cover(); }
        else if let Some(cover) = self.sleep_cover { let _ = self.conn.unmap_window(cover); }
        self.keep_backlight_awake();
        sleep_log(&format!("screensaver {} (panel bound: {})", if asleep { "on" } else { "off" }, self.panel_seat.is_some()));
        let _ = self.conn.flush();
    }

    /// At startup: adopt the server's screensaver state.
    pub(crate) fn sync_screen_sleep_with_server(&mut self) {
        let on = self
            .conn
            .screensaver_query_info(self.root)
            .ok()
            .and_then(|c| c.reply().ok())
            .is_some_and(|info| info.state == u8::from(x11rb::protocol::screensaver::State::ON));
        sleep_log(&format!("startup: X screensaver {}", if on { "on" } else { "off" }));
        self.set_screen_asleep(on);
    }

    /// Awake, the backlight must be powered. A wake that lands while the
    /// backlight driver is still resuming (Power after a suspend) loses our
    /// bl_power write and the driver restores powerdown: black screen with
    /// the session awake. Checked every couple of seconds from the run loop.
    pub(crate) fn keep_backlight_awake(&mut self) {
        let gate = self.panel_gate.clone();
        // The helper owns this gate only while writing the physical device.
        // A busy helper must never stall X event handling. Retry next tick.
        let Ok(_guard) = gate.try_lock() else { return };
        let path = self.panel_path();
        let before = self.sleeping_panel.pending();
        if self.sleeping_panel.sync(self.screen_asleep, path.as_deref(), self.settings.brightness_percent) {
            let _ = self.conn.force_screen_saver(ScreenSaver::RESET);
            let _ = self.conn.flush();
        }
        if before && !self.sleeping_panel.pending() {
            self.read_selected_brightness();
        }
    }

    pub(crate) fn raise_sleep_cover(&self) {
        if let Some(cover) = self.sleep_cover {
            let _ = self
                .conn
                .configure_window(cover, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
        }
    }

    fn show_sleep_cover(&mut self) {
        let cover = match self.sleep_cover {
            Some(w) => w,
            None => {
                let Ok(w) = self.conn.generate_id() else { return };
                let aux = CreateWindowAux::new()
                    .background_pixel(0)
                    .override_redirect(1)
                    .cursor(x11rb::NONE)
                    .event_mask(
                        EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION,
                    );
                if self
                    .conn
                    .create_window(
                        x11rb::COPY_DEPTH_FROM_PARENT,
                        w,
                        self.root,
                        0,
                        0,
                        self.screen_width,
                        self.screen_height,
                        0,
                        WindowClass::INPUT_OUTPUT,
                        x11rb::COPY_FROM_PARENT,
                        &aux,
                    )
                    .is_err()
                {
                    return;
                }
                self.sleep_cover = Some(w);
                w
            }
        };
        let _ = self.conn.configure_window(
            cover,
            &ConfigureWindowAux::new()
                .x(0)
                .y(0)
                .width(u32::from(self.screen_width))
                .height(u32::from(self.screen_height))
                .stack_mode(StackMode::ABOVE),
        );
        let _ = self.conn.map_window(cover);
    }

    pub(crate) fn set_compositor_enabled(&mut self, enabled: bool) -> AnyResult<()> {
        if enabled {
            if self.compositor_active || init_light_compositor(&self.conn, self.root) {
                self.compositor_active = true;
                self.settings.compositor_enabled = true;
                self.settings.display_status = Some("Compositor enabled".to_string());
            } else {
                self.settings.compositor_enabled = false;
                self.settings.display_status =
                    Some("Composite extension unavailable or already owned".to_string());
            }
        } else {
            self.settings.compositor_enabled = false;
            if self.compositor_active {
                match disable_light_compositor(&self.conn, self.root) {
                    Ok(()) => {
                        self.compositor_active = false;
                        self.settings.display_status = Some("Compositor disabled".to_string());
                    }
                    Err(err) => {
                        self.settings.display_status =
                            Some(format!("Compositor off after restart: {err}"));
                    }
                }
            } else {
                self.settings.display_status = Some("Compositor disabled".to_string());
            }
        }
        save_app_commands(&self.settings)?;
        Ok(())
    }

    pub(crate) fn set_power_mode(&mut self, mode: PowerMode) -> AnyResult<()> {
        self.power_mode_version += 1;
        self.power_mode_checked_at = Some(Instant::now());
        if read_cached_power_mode() == Some(mode) {
            self.settings.power_mode = mode;
            return Ok(());
        }
        if let Some(_lock) = try_tmp_file_lock(
            POWER_PROFILE_LOCK_PATH,
            IDLE_CHECK_INTERVAL + Duration::from_secs(5),
        ) {
            if read_cached_power_mode() != Some(mode) {
                write_power_mode_cache(mode)?;
                let mut cmd = Command::new("powerprofilesctl");
                cmd.args(["set", mode.command_value()]);
                spawn_detached(cmd);
            }
        }
        self.settings.power_mode = mode;
        Ok(())
    }

    pub(crate) fn selected_app_command(&self, kind: DefaultAppKind) -> &str {
        match kind {
            DefaultAppKind::Terminal => &self.settings.terminal_command,
            DefaultAppKind::Browser => &self.settings.browser_command,
            DefaultAppKind::Photo => &self.settings.photo_command,
            DefaultAppKind::Video => &self.settings.video_command,
        }
    }

    pub(crate) fn available_apps(&self, kind: DefaultAppKind) -> &[InstalledApp] {
        match kind {
            DefaultAppKind::Terminal => &self.terminal_apps,
            DefaultAppKind::Browser => &self.browser_apps,
            DefaultAppKind::Photo => &self.photo_apps,
            DefaultAppKind::Video => &self.video_apps,
        }
    }

    pub(crate) fn set_selected_app_command(&mut self, kind: DefaultAppKind, command: String) {
        match kind {
            DefaultAppKind::Terminal => self.settings.terminal_command = command,
            DefaultAppKind::Browser => self.settings.browser_command = command,
            DefaultAppKind::Photo => self.settings.photo_command = command,
            DefaultAppKind::Video => self.settings.video_command = command,
        }
    }

    pub(crate) fn test_terminal_launch(&mut self, command: &str, label: &str) {
        self.settings.app_status = Some(
            if !command.trim().is_empty() && self.spawn_configured_app(command, None) {
                format!("Launched {label}.")
            } else {
                format!("Could not launch {label}; try another terminal.")
            },
        );
    }

    pub(crate) fn launch_terminal(&mut self) {
        let selected = if self.settings.terminal_command.trim().is_empty() {
            if let Some(files_bin) = aurora_files_binary() {
                // Prefer the bundled Aurora Files tabbed terminal.
                format!("\"{files_bin}\" --terminal")
            } else {
                self.available_apps(DefaultAppKind::Terminal)
                    .first()
                    .map(|app| app.command.clone())
                    .unwrap_or_default()
            }
        } else {
            self.settings.terminal_command.clone()
        };
        if !self.spawn_configured_app(&selected, None) {
            self.settings.app_status =
                Some("Could not launch terminal; select another one in Apps settings.".to_string());
        }
    }

    pub(crate) fn launch_browser(&mut self) {
        let selected = if self.settings.browser_command.trim().is_empty() {
            self.available_apps(DefaultAppKind::Browser)
                .first()
                .map(|app| app.command.clone())
                .unwrap_or_default()
        } else {
            self.settings.browser_command.clone()
        };
        if !self.spawn_configured_app(&selected, None) {
            self.settings.app_status =
                Some("Could not launch browser; select another one in Apps settings.".to_string());
        }
    }

    pub(crate) fn launch_desktop_app_matching(
        &mut self,
        name_fragments: &[&str],
        fallback_commands: &[&str],
    ) -> bool {
        let entries = read_desktop_entries();
        for fragment in name_fragments {
            if let Some(entry) = entries.iter().find(|entry| {
                entry.name.to_ascii_lowercase().contains(&fragment.to_ascii_lowercase())
                    && !entry.command.trim().is_empty()
            }) {
                if self.spawn_configured_app(&entry.command, None) {
                    return true;
                }
            }
        }
        fallback_commands
            .iter()
            .any(|command| self.spawn_configured_app(command, None))
    }

    pub(crate) fn spawn_configured_app(&self, command: &str, path: Option<&Path>) -> bool {
        if command.trim().is_empty() {
            return false;
        }
        let mut cmd = Command::new("sh");
        cmd.env("DISPLAY", &self.display)
            .arg("-c")
            .arg(if path.is_some() {
                format!("exec {command} \"$1\"")
            } else {
                format!("exec {command}")
            })
            .arg("aurora-launch");
        if let Some(path) = path {
            cmd.arg(path);
        }
        apply_pulse_env_defaults(&mut cmd);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let Ok(mut child) = cmd.spawn() else {
            return false;
        };
        thread::sleep(Duration::from_millis(120));
        match child.try_wait() {
            Ok(Some(status)) => status.success(),
            Ok(None) => {
                thread::spawn(move || {
                    let _ = child.wait();
                });
                true
            }
            Err(_) => false,
        }
    }

    /// Launch the standalone Aurora Files app at `path`. Returns false when
    /// the binary is not available (callers fall back to the built-in UI).
    pub(crate) fn launch_file_manager(&self, path: &Path) -> bool {
        let Some(files_bin) = aurora_files_binary() else {
            return false;
        };
        let mut cmd = Command::new(files_bin);
        cmd.env("DISPLAY", &self.display).arg(path);
        spawn_detached(cmd);
        true
    }

    /// Open `path` as a new tab in the active Aurora Files window. If no
    /// suitable window exists, launch Aurora Files normally.
    pub(crate) fn open_file_manager_tab(&mut self, path: &Path) -> bool {
        let is_files_window = |window: Window| {
            self.clients.get(&window).is_some_and(|info| {
                self.window_class(info.window).contains("aurora-files")
                    && self.window_title(info.window) == "Aurora Files"
            })
        };
        let target = self
            .active_client
            .filter(|window| is_files_window(*window))
            .or_else(|| {
                self.focus_history
                    .iter()
                    .rev()
                    .copied()
                    .find(|window| is_files_window(*window))
            })
            .or_else(|| {
                self.clients
                    .keys()
                    .copied()
                    .find(|window| is_files_window(*window))
            });
        let Some(target) = target else {
            return self.launch_file_manager(path);
        };
        let Some(info) = self.clients.get(&target).copied() else {
            return self.launch_file_manager(path);
        };
        let Ok(message_atom) = self.atom(b"_AURORA_FILES_OPEN_FOLDER_TAB") else {
            return self.launch_file_manager(path);
        };
        let Ok(path_atom) = self.atom(b"_AURORA_FILES_FOLDER_TAB_PATH") else {
            return self.launch_file_manager(path);
        };
        let Ok(utf8_atom) = self.atom(b"UTF8_STRING") else {
            return self.launch_file_manager(path);
        };
        if self
            .conn
            .change_property8(
                PropMode::REPLACE,
                info.window,
                path_atom,
                utf8_atom,
                path.to_string_lossy().as_bytes(),
            )
            .is_err()
        {
            return self.launch_file_manager(path);
        }
        let event = ClientMessageEvent::new(32, info.window, message_atom, [0, 0, 0, 0, 0]);
        if self
            .conn
            .send_event(false, info.window, EventMask::NO_EVENT, event)
            .is_err()
            || self.conn.flush().is_err()
        {
            return self.launch_file_manager(path);
        }
        let _ = self.focus_window(target);
        true
    }

    /// Launch Aurora Files with its terminal focused.
    pub(crate) fn launch_file_manager_terminal(&self, path: &Path) -> bool {
        let Some(files_bin) = aurora_files_binary() else {
            return false;
        };
        let mut cmd = Command::new(files_bin);
        cmd.env("DISPLAY", &self.display)
            .arg("--terminal")
            .arg(path);
        spawn_detached(cmd);
        true
    }

    /// Launch a minimal image-only screenshot viewer. The viewer owns its
    /// timeout and exits automatically after one minute.
    pub(crate) fn launch_screenshot_viewer(&self, path: &Path) -> bool {
        let Some(files_bin) = aurora_files_binary() else {
            return false;
        };
        let mut cmd = Command::new(files_bin);
        cmd.env("DISPLAY", &self.display)
            .arg("--image-viewer")
            .arg(path);
        spawn_detached(cmd);
        true
    }

    pub(crate) fn spawn_first_available(&self, names: &[&str], args: &[&str]) {
        for name in names {
            if command_exists(name) {
                let mut cmd = Command::new(name);
                cmd.env("DISPLAY", &self.display).args(args);
                apply_pulse_env_defaults(&mut cmd);
                spawn_detached(cmd);
                break;
            }
        }
    }

}

/// Screen-sleep trace line in the session log (rare: a few per sleep).
pub(crate) fn sleep_log(msg: &str) {
    let now = OffsetDateTime::now_utc();
    eprintln!(
        "aurora-wm: [{:02}:{:02}:{:02}] sleep: {msg}",
        now.hour(),
        now.minute(),
        now.second()
    );
}


/// Startup can race Xorg's first mode list with Settings closed. Retry until
/// success, independently of UI visibility and without spinning.
pub(crate) fn output_query_retry(failures: &mut u32, succeeded: bool) -> Option<Duration> {
    if succeeded { *failures = 0; return None; }
    let seconds = (1u64 << (*failures).min(5)).min(30);
    *failures = failures.saturating_add(1);
    Some(Duration::from_secs(seconds))
}

/// The path to exec for a restart: `/proc/self/exe` gains a " (deleted)"
/// suffix once an update renames a new binary over the running one.
fn restart_executable(path: &Path) -> Option<PathBuf> {
    let text = path.to_str()?;
    let original = Path::new(text.strip_suffix(" (deleted)").unwrap_or(text));
    original.is_file().then(|| original.to_path_buf())
}

#[cfg(test)]
mod restart_tests {
    use super::*;

    #[test]
    fn restart_uses_the_replaced_binary_path() {
        let dir = env::temp_dir().join(format!("aurora-restart-{}", process::id()));
        let _ = fs::create_dir_all(&dir);
        let exe = dir.join("aurora-wm");
        fs::write(&exe, b"").unwrap();
        let deleted = PathBuf::from(format!("{} (deleted)", exe.display()));
        assert_eq!(restart_executable(&deleted), Some(exe.clone()));
        assert_eq!(restart_executable(&exe), Some(exe.clone()));
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(restart_executable(&deleted), None);
    }
}
