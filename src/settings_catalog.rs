//! Searchable controls and values of every tab. Looking up a setting never applies it.
use crate::*;
use crate::settings_list::{tagged, Entries, Entry, RowAction};

fn control(rows: &mut Entries, section: &'static str, name: &str, value: impl Into<String>, y: i32) {
    rows.push(Entry::new(section, name, name, value, String::new(), vec![], RowAction::Reveal(y)));
}

fn info(rows: &mut Entries, section: &'static str, name: &str, value: impl Into<String>) {
    rows.push(Entry::new(section, name, name, value, String::new(), vec![], RowAction::Details));
}

impl Aurora {
    pub(crate) fn tab_entries(&self, tab: SettingsTab) -> Entries {
        let mut rows = Vec::new();
        let s = &self.settings;
        let cache = &self.settings_cache;
        let on = |value: bool| if value { "On" } else { "Off" };
        match tab {
            SettingsTab::Display => {
                for output in &self.outputs { control(&mut rows, "Outputs", &output.name, if output.primary { "Primary display" } else { "Connected display" }, 133); }
                if self.outputs.len() > 1 { control(&mut rows, "Display settings", "Display layout", "Extend · Mirror", 133); }
                control(&mut rows, "Display settings", "Resolution", self.display_modes.get(s.selected_mode).map(|m| m.label()).unwrap_or_default(), 175);
                control(&mut rows, "Display settings", "Scale", format!("Desktop and app scale · 1× / 2× / 3× · current {}×", crate::scale::gdk_scale()), 223);
                control(&mut rows, "Display settings", "Rotation", "Auto · Off · 90° · 180° · 270°", 285);
                control(&mut rows, "Display settings", "Refresh rate", self.display_modes.get(s.selected_mode).map(|m| m.label()).unwrap_or_default(), 354);
                control(&mut rows, "Display settings", "Compositor", on(s.compositor_enabled), 354);
                control(&mut rows, "Display settings", "Brightness", format!("{}%", s.brightness_percent), 89);
                control(&mut rows, "Display settings", "Sleep after", if s.sleep_after_secs == 0 { "never".into() } else { format!("{} minutes", s.sleep_after_secs / 60) }, 412);
                for mode in &self.display_modes {
                    let id = format!("{}/{}", mode.output.as_deref().unwrap_or_default(), mode.randr_id);
                    rows.push(Entry::new("Resolution modes", id, mode.label(), "Resolution · refresh rate", String::new(), vec![], RowAction::Reveal(175)));
                }
                if let Some(status) = &s.display_status { info(&mut rows, "Status", "Display status", status); }
            }
            SettingsTab::Power => {
                control(&mut rows, "Power settings", "Auto power saver", format!("{} · {} minutes", on(s.auto_power_saver_enabled), s.auto_power_saver_minutes), 144);
                control(&mut rows, "Power settings", "Power profile", format!("{} · Battery saver / Balanced / Performance", s.power_mode.label()), 231);
                self.add_hardware_entries(&mut rows, tab);
            }
            SettingsTab::Wallpaper => {
                for (i, asset) in WALLPAPERS.iter().enumerate() {
                    control(&mut rows, "Wallpapers", asset.name, if self.wallpaper_index == i { "Current wallpaper" } else { "Wallpaper" }, 131);
                }
            }
            SettingsTab::Audio => {
                let volume = cache.audio_volume.flatten().map(|v| format!("{v}%")).unwrap_or_else(|| "Unavailable".into());
                control(&mut rows, "Audio settings", "Volume", if cache.audio_muted { format!("{volume} · muted") } else { volume }, 145);
                for (group, devices, y) in [("Output devices", &cache.audio_outputs, 247), ("Input devices", &cache.audio_inputs, 418)] {
                    control(&mut rows, group, group, "Audio device", y);
                    for dev in devices.iter().flatten() {
                        let id = match dev.backend {
                            AudioBackend::Pulse => format!("pulse:{}", dev.name),
                            AudioBackend::WirePlumber => format!("wireplumber:{}", dev.id),
                        };
                        rows.push(Entry::new(group, id, &dev.label, format!("{}{}", dev.name, if dev.is_default { " · Default" } else { "" }), String::new(), vec![], RowAction::Details));
                    }
                }
                if let Some(status) = &s.audio_status { info(&mut rows, "Status", "Audio status", status); }
            }
            SettingsTab::Network => {
                let g = self.wifi_layout();
                control(&mut rows, "Network settings", "Restart network", "Network manager", 38);
                control(&mut rows, "Network settings", "Wi-Fi radio", s.wifi_radio_enabled.map(on).unwrap_or("Unknown"), g.card_y + 26);
                control(&mut rows, "Network settings", "Refresh Wi-Fi", "Scan nearby wireless networks", g.card_y + 26);
                if let Some(wifi) = s.wifi_connected.as_ref().and_then(Option::as_ref) {
                    rows.push(Entry::new("Current connection", &wifi.ssid, &wifi.ssid, format!("Connected · {} · {}", wifi.device, wifi.ip.as_deref().unwrap_or("No IP address")), String::new(), vec![], RowAction::Details));
                    control(&mut rows, "Current connection", "Disconnect", &wifi.ssid, g.card_y + 26);
                }
                for network in &s.wifi_networks {
                    rows.push(Entry::new("Wi-Fi networks", &network.ssid, &network.ssid, "Nearby Wi-Fi network", String::new(), vec![], RowAction::Wifi));
                }
                for line in cache.network_details.iter().flatten() {
                    let interface = line.split_once("  ").map_or(line.as_str(), |(name, _)| name);
                    rows.push(Entry::new("Network interfaces", interface, line, "Current status", String::new(), vec![], RowAction::Details));
                }
                if let Some(status) = &s.wifi_status { info(&mut rows, "Status", "Wi-Fi status", status); }
            }
            SettingsTab::Bluetooth => {
                control(&mut rows, "Bluetooth settings", "Add device", "Open Bluetooth manager", 251);
                control(&mut rows, "Bluetooth settings", "Connected devices", "Bluetooth devices", 116);
                for device in cache.bluetooth_devices.iter().flatten() {
                    let address = device.split_once(' ').map_or(device.as_str(), |(address, _)| address);
                    rows.push(Entry::new("Connected devices", address, device, "Bluetooth", String::new(), vec![], RowAction::Details));
                }
            }
            SettingsTab::Apps => {
                for kind in [DefaultAppKind::Terminal, DefaultAppKind::Browser, DefaultAppKind::Photo, DefaultAppKind::Video] {
                    control(&mut rows, kind.label(), &format!("Default {}", kind.label()), "Default apps", 109);
                    for app in self.available_apps(kind) {
                        rows.push(Entry::new(kind.label(), &app.command, &app.name, &app.command, String::new(), vec![], RowAction::App(kind)));
                    }
                }
                control(&mut rows, "App settings", "Terminal command", &s.terminal_command, 435);
                if let Some(status) = &s.app_status { info(&mut rows, "Status", "App status", status); }
            }
            SettingsTab::Shortcuts => {
                control(&mut rows, "Pointer settings", "Pointer speed", "Mouse movement acceleration", 138);
                control(&mut rows, "Pointer settings", "Scroll speed", format!("{:.2}×", s.input.speeds.scroll as f32 / 100.0), 232);
                control(&mut rows, "Touchpad settings", "Tap to click", on(s.input.tap_to_click), crate::input_settings::TAP_ROW_Y + 25);
                for (i, (_, name)) in SHORTCUT_ACTIONS.iter().enumerate() {
                    control(&mut rows, "Keyboard shortcuts", name, format_shortcut(shortcut_by_index(&s.shortcuts, i)), crate::input_settings::SHORTCUT_TOP + 19 + i as i32 * crate::input_settings::SHORTCUT_STRIDE);
                }
            }
            SettingsTab::Multitask => {
                control(&mut rows, "Dock", "Merge dock into topbar", on(s.dock_in_topbar), 125);
                for (i, (name, active)) in multitask_icon_items(s.topbar_icons).into_iter().enumerate() {
                    control(&mut rows, "Topbar icons", name, on(active), MULTITASK_ROW_Y + (i / 2) as i32 * MULTITASK_ROW_H + 14);
                }
            }
            SettingsTab::About => {
                let about = self.settings_cache.about.as_ref();
                let wm_ver = concat!("v", env!("CARGO_PKG_VERSION"));
                let wm_path = about.map_or("Reading…", |a| a.wm_path.as_str());
                let wm_args = about.map_or("", |a| a.wm_args.as_str());
                let mut wm_notes = vec![format!("Window manager · Aurora WM {wm_ver}")];
                if !wm_args.is_empty() {
                    wm_notes.push(format!("Parameters: {wm_args}"));
                }
                rows.push(Entry::about_row("Session", "aurora-wm", "Aurora WM", wm_path, wm_args, wm_ver, wm_notes));

                let x_name = about.map_or("X11", |a| a.server_name.as_str());
                let x_path = about.map_or("Reading…", |a| a.server_path.as_str());
                let x_args = about.map_or("", |a| a.server_args.as_str());
                let x_ver = about.map_or("", |a| a.server_version.as_str());
                let mut x_notes = Vec::new();
                if let Some(a) = about {
                    x_notes.push(format!("X server · {}", a.server_version_full));
                    if a.server_path_from_launch {
                        x_notes.push("Executable path from launch command (procfs hid /exe)".into());
                    }
                    if !a.server_args.is_empty() {
                        x_notes.push(format!("Parameters: {}", a.server_args));
                    }
                }
                rows.push(Entry::about_row("Session", "x-server", x_name, x_path, x_args, x_ver, x_notes));

                rows.push(Entry::about_row("Session", "Display", "Display", &self.display, "", "", vec![]));
                rows.push(Entry::about_row("Session", "Uptime", "Uptime", crate::about::uptime(), "", "", vec![]));
                rows.push(Entry::about_row("Session", "Date", "Date", crate::about::date(), "", "", vec![]));
                self.add_hardware_entries(&mut rows, tab);
            }
            SettingsTab::Startup => rows.extend(cache.startup.iter().flatten().cloned()),
        }
        if tab == SettingsTab::Startup { rows } else { tagged(rows, tab) }
    }

    fn add_hardware_entries(&self, rows: &mut Entries, tab: SettingsTab) {
        let m = &self.metrics;
        if tab == SettingsTab::About {
            rows.push(Entry::about_row(
                "Computer",
                "CPU",
                "CPU",
                &m.cpu_model,
                "",
                clock_and_load(m.cpu_mhz, m.cpu_status.clone()),
                vec![],
            ));
            for gpu in &m.gpu_usage {
                let source = match gpu.load {
                    GpuLoad::Percent(_) => "Device utilization reported by the graphics driver.",
                    GpuLoad::VisibleEngines(_) => GPU_ESTIMATE_HINT,
                    GpuLoad::Sleeping => "The adapter is runtime-suspended.",
                    GpuLoad::Unavailable => "The driver did not provide a usable activity reading.",
                };
                let kind = gpu.kind_label();
                let extra = if kind == "GPU" { "" } else { kind };
                rows.push(Entry::about_row(
                    "Computer",
                    &gpu.name,
                    "GPU",
                    &gpu.name,
                    extra,
                    gpu.status(),
                    vec![format!("{kind} · {}", gpu.status()), source.to_owned()],
                ));
            }
            let nics = if m.nics.is_empty() { "None".to_owned() } else { m.nics.join(", ") };
            rows.push(Entry::about_row("Computer", "NIC", "NIC", nics, "", "", vec![]));
            return;
        }
        info(rows, "Computer", "CPU", format!("{} · {}", m.cpu_model, clock_and_load(m.cpu_mhz, m.cpu_status.clone())));
        if tab == SettingsTab::Power {
            info(rows, "Computer", "RAM", format!("{} / {}", format_kib(m.ram_used_kb), format_kib(m.ram_total_kb)));
            info(rows, "Computer", "Swap", format!("{} / {}", format_kib(m.swap_used_kb), format_kib(m.swap_total_kb)));
        }
        for gpu in &m.gpu_usage {
            let source = match gpu.load {
                GpuLoad::Percent(_) => "Device utilization reported by the graphics driver.",
                GpuLoad::VisibleEngines(_) => GPU_ESTIMATE_HINT,
                GpuLoad::Sleeping => "The adapter is runtime-suspended.",
                GpuLoad::Unavailable => "The driver did not provide a usable activity reading.",
            };
            rows.push(Entry::new("Computer", &gpu.name, &gpu.name, format!("{} · {}", gpu.kind_label(), gpu.status()),
                String::new(), vec![source.to_owned()], RowAction::Details));
        }
        if tab == SettingsTab::Power {
            for swap in &m.swaps { info(rows, "Computer", &swap.path, format!("{} · {} / {}", if swap.zram { "Zram" } else { "Swap" }, format_kib(swap.used_kb), format_kib(swap.size_kb))); }
            info(rows, "Computer", "Battery", m.battery.as_ref().map(BatteryStatus::summary).unwrap_or_else(|| "Unavailable".into()));
        } else {
            info(rows, "Computer", "NIC", m.nics.join(", "));
        }
    }
}
