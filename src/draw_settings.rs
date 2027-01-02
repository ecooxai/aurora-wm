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
use crate::layout::*;
use crate::draw_helpers::*;
use crate::pixels::*;
use crate::system::*;
use crate::textutil::*;
use crate::procutil::*;
use crate::files::*;

const POWER_TEXT_SIZE: f32 = 12.5;
const POWER_COLUMN_GAP: i32 = 10;
const POWER_RIGHT_MARGIN: i32 = 14;

fn power_rail_x(width: i32) -> i32 {
    width - POWER_RIGHT_MARGIN + 5
}

pub(crate) fn power_rail_target(width: i32, view: crate::settings_list::Viewport, count: usize, x: i32, y: i32) -> Option<usize> {
    let in_gutter = (power_rail_x(width) - 4..width).contains(&x);
    let in_track = (view.top..view.top + view.step * view.rows as i32).contains(&y);
    (count > view.rows && in_gutter && in_track).then(|| view.rail_offset(count, y))
}

pub(crate) struct PowerRow {
    label: &'static str,
    detail: String,
    clock_mhz: Option<ClockRate>,
    status: String,
}

impl PowerRow {
    fn new(label: &'static str, detail: impl Into<String>, clock_mhz: Option<ClockRate>, status: impl Into<String>) -> Self {
        Self { label, detail: detail.into(), clock_mhz, status: status.into() }
    }
}

struct PowerColumns {
    label_x: i32,
    detail_x: i32,
    clock_right: i32,
    right: i32,
}

impl PowerColumns {
    fn new(width: i32, bold: &Font<'static>) -> Self {
        let label_x = SIDEBAR_WIDTH + 36;
        let detail_x = label_x + if width < i32::from(SETTINGS_MIN_WIDTH) { 43 } else { 62 };
        let right = width - POWER_RIGHT_MARGIN;
        // Reserve the complete load column, including the longest GPU state.
        let load_width = measure_text(bold, "100%", POWER_TEXT_SIZE)
            .max(measure_text(bold, "Unavailable", POWER_TEXT_SIZE));
        Self { label_x, detail_x, clock_right: right - load_width - POWER_COLUMN_GAP, right }
    }

    fn detail_right(&self, bold: &Font<'static>, clock: Option<&str>, status: &str) -> i32 {
        if let Some(clock) = clock {
            self.clock_right - measure_text(bold, clock, POWER_TEXT_SIZE) - POWER_COLUMN_GAP
        } else if status.is_empty() {
            self.right
        } else {
            self.right - measure_text(bold, status, POWER_TEXT_SIZE) - POWER_COLUMN_GAP
        }
    }

    fn battery_rows(&self, battery: Option<&BatteryStatus>, regular: &Font<'static>, bold: &Font<'static>) -> Vec<PowerRow> {
        let Some(battery) = battery else {
            return vec![PowerRow::new("Battery", "No system battery", None, "")];
        };
        let mut rows = Vec::new();
        for reading in &battery.readings {
            let watts = reading.wattage_label();
            let width = self.detail_right(bold, None, &watts) - self.detail_x;
            for (i, line) in crate::settings_list::wrapped(regular, &reading.description, width).into_iter().enumerate() {
                let label = if rows.is_empty() { "Battery" } else { "" };
                let status = if i == 0 { watts.as_str() } else { "" };
                rows.push(PowerRow::new(label, line, None, status));
            }
        }
        rows
    }

    fn draw(&self, c: &mut Canvas, regular: &Font<'static>, bold: &Font<'static>, row: &PowerRow, y: i32) {
        let clock = row.clock_mhz.map(ClockRate::label);
        let detail_right = self.detail_right(bold, clock.as_deref(), &row.status);
        let detail = crate::settings_list::fit(regular, &row.detail, POWER_TEXT_SIZE, detail_right - self.detail_x);
        c.draw_text(regular, row.label, self.label_x, y, 12.0, MUTED);
        c.draw_text(regular, &detail, self.detail_x, y, POWER_TEXT_SIZE, INK);
        if let Some(clock) = clock {
            c.draw_text_right(bold, &clock, self.clock_right, y, POWER_TEXT_SIZE, MINT_DARK);
        }
        c.draw_text_right(bold, &row.status, self.right, y, POWER_TEXT_SIZE, MINT_DARK);
    }
}

impl Aurora {
    pub(crate) fn draw_settings_sidebar(&self, c: &mut Canvas) {
        let scroll = self.settings.sidebar_scroll.min(self.sidebar_scroll_max());
        c.clip_rows(Some((14, i32::from(c.height) - 14)));
        for (idx, tab) in SettingsTab::ALL.iter().enumerate() {
            let y = SETTINGS_SIDEBAR_TOP + idx as i32 * SETTINGS_SIDEBAR_STRIDE - scroll;
            let active = *tab == self.settings.tab;
            if active {
                c.draw_round_rect(
                    13,
                    y - 4,
                    SIDEBAR_WIDTH - 26,
                    35,
                    10,
                    Color::rgba(119, 215, 198, 92),
                );
            }
            draw_sidebar_icon(c, idx, 28, y + 12, if active { MINT_DARK } else { MUTED });
        }
        c.clip_rows(None);
    }

    pub(crate) fn draw_multitask_tab(&self, c: &mut Canvas) {
        let sx = SIDEBAR_WIDTH + 24;
        let card_w = i32::from(c.width) - sx - 24;
        c.draw_text(&self.bold, "Multitask", sx, 22, 24.0, INK);
        c.draw_text(&self.regular, "Dock placement and the icons on the topbar.", sx, 54, 13.0, MUTED);

        // Dock placement. The switch row (86..132) is hit-tested in settings_events.
        draw_card(c, sx, 86, card_w, 132);
        c.draw_text(&self.bold, "Merge dock into topbar", sx + 16, 105, 16.0, INK);
        c.draw_text(&self.regular, "Keep Files and running apps beside workspaces.", sx + 16, 144, 12.0, MUTED);
        c.draw_text(&self.regular, "The clock moves beside the topbar icons.", sx + 16, 171, 12.0, MUTED);
        draw_switch(c, i32::from(c.width) - 80, 103, self.settings.dock_in_topbar);

        // Topbar icons: a two-column grid, filled row by row in MULTITASK_ICONS order.
        draw_card(c, sx, MULTITASK_ICONS_CARD_Y, card_w, 0);
        c.draw_text(&self.bold, "Topbar icons", sx + 16, MULTITASK_ICONS_CARD_Y + 14, 15.0, INK);
        c.draw_text(
            &self.regular,
            "Hidden icons take no space. Recording stays visible while it runs.",
            sx + 16,
            MULTITASK_ICONS_CARD_Y + 36,
            12.0,
            MUTED,
        );
        let col_w = (card_w - 32) / 2;
        for (index, (label, on)) in multitask_icon_items(self.settings.topbar_icons).iter().enumerate() {
            let col = (index % 2) as i32;
            let row = (index / 2) as i32;
            let x = sx + 16 + col * col_w;
            let y = MULTITASK_ROW_Y + row * MULTITASK_ROW_H;
            c.draw_text(&self.regular, label, x, y + 6, 13.0, INK);
            draw_switch(c, x + col_w - 64, y, *on);
        }
        c.draw_text(
            &self.regular,
            "Click Aurora to open the start menu.",
            sx,
            MULTITASK_ROW_Y + 4 * MULTITASK_ROW_H + 18,
            13.0,
            MUTED,
        );
    }

    pub(crate) fn draw_display_tab(&self, c: &mut Canvas) {
        let sx = SIDEBAR_WIDTH + 24;
        let l = DisplayLayout::new(i32::from(c.width));
        c.draw_text(&self.bold, "Display", sx, 22, 24.0, INK);
        let external = self.current_external_layout().is_some();
        let output_w = l.output_w();
        let name = self.current_display_output().unwrap_or("No connected output");
        c.draw_round_rect(sx, 119, output_w, 30, 8, Color::rgb(226, 240, 245));
        let suffix = if self.outputs.len() > 1 { "  ›" } else { "" };
        let name = compact(name, ((output_w - 60) / 7).max(5) as usize);
        c.draw_text(&self.bold, &format!("Output  {name}{suffix}"), sx + 9, 126, 12.5, INK);
        if external {
            let actual = self.current_display_output().and_then(|n| crate::outputs::layout(&self.outputs, n));
            for (i, layout, label) in [(0, crate::outputs::Layout::Extend, "Extend"), (1, crate::outputs::Layout::Mirror, "Mirror")] {
                let (x, w) = l.layout_button(i);
                let fill = if actual == Some(layout) { Color::rgb(171, 233, 216) } else { Color::rgb(232, 240, 243) };
                c.draw_round_rect(x, 119, w, 30, 8, fill);
                c.draw_text_center(&self.bold, label, x + w / 2, 126, 12.5, INK);
            }
        } else if self.outputs.len() > 1 {
            c.draw_text(&self.regular, "Main display", sx + output_w + 12, 126, 12.0, MUTED);
        }
        let (native_w, native_h) = self.native_screen_size();
        let scale = crate::scale::gdk_scale();
        let mode = rotation_mode();
        let sensor = accelerometer_available();
        for kind in DisplaySelector::ALL {
            let index = match kind {
                DisplaySelector::Resolution => self.settings.selected_mode,
                DisplaySelector::Scale => GDK_SCALE_CHOICES.iter().position(|&s| s == scale).unwrap_or(0),
                DisplaySelector::Rotation => ROTATION_CHOICES.iter().position(|&(r, _)| r == mode).unwrap_or(0),
            };
            let y = kind.y();
            let open = self.settings.display_dropdown_open && self.settings.display_selector == kind;
            c.draw_text(&self.bold, kind.label(), sx + 12, y + 10, 15.0, INK);
            c.draw_round_rect(l.dd_x, y, l.dd_w, SELECT_H, 8, if open { Color::rgb(198, 231, 243) } else { Color::rgb(225, 239, 242) });
            if !open && self.settings.display_key_focus && self.settings.display_selector == kind {
                c.draw_round_rect(l.dd_x, y + 6, 3, SELECT_H - 12, 1, MINT_DARK);
            }
            let text = crate::settings_list::fit(&self.bold, &self.display_option(kind, index), 13.0, l.dd_w - 34);
            c.draw_text(&self.bold, &text, l.dd_x + 10, y + 11, 13.0, INK);
            draw_chevron(c, l.dd_x + l.dd_w - 13, y + SELECT_H / 2, open, SOFT_INK);
        }
        let (desk_w, desk_h) = (native_w / scale as u16, native_h / scale as u16);
        let hint = format!("Desktop {desk_w} × {desk_h} at {scale}×. Open apps keep their scale.");
        c.draw_text(&self.regular, &crate::settings_list::fit(&self.regular, &hint, 11.0, l.card_w - 24), sx + 12, 247, 11.0, MUTED);
        let (hint, hint_color): (Cow<str>, Color) = match (mode, sensor) {
            (RotationMode::Auto, true) => ("Turns the screen when you rotate the iPad".into(), MUTED),
            (RotationMode::Auto, false) => (
                "Auto: sensor unavailable this boot - stays upright; pick an angle to lock".into(),
                Color::rgb(196, 110, 24),
            ),
            (fixed, sensor) => {
                let angle = match fixed {
                    RotationMode::Left => "90°",
                    RotationMode::Inverted => "180°",
                    RotationMode::Right => "270°",
                    _ => "0° (upright)",
                };
                let mut text = format!("Locked at {angle}");
                if !sensor {
                    text.push_str(" · auto: sensor unavailable this boot");
                }
                (text.into(), MUTED)
            }
        };
        c.draw_text(&self.regular, &crate::settings_list::fit(&self.regular, &hint, 11.0, l.card_w - 24), sx + 12, 309, 11.0, hint_color);

        // Refresh rate + compositor.
        draw_card(c, sx, l.refresh_card_y, l.card_w, 0);
        c.draw_text(&self.bold, "Refresh rate", sx + 16, l.refresh_y, 15.0, INK);
        let refresh = self
            .display_modes
            .get(self.settings.selected_mode)
            .and_then(|m| m.refresh)
            .unwrap_or(60.0);
        c.draw_text(&self.bold, &format!("{refresh:.2} Hz"), sx + 16, l.refresh_y + 22, 12.0, MINT_DARK);
        c.draw_text(
            &self.regular,
            &format!("desktop {native_w}×{native_h}"),
            sx + 78,
            l.refresh_y + 23,
            11.0,
            MUTED,
        );
        let compositor_label_x = l.switch_x - 7 - measure_text(&self.bold, "Compositor", 15.0);
        c.draw_text(&self.bold, "Compositor", compositor_label_x, l.refresh_y, 15.0, INK);
        draw_switch(c, l.switch_x, l.refresh_y - 2, self.settings.compositor_enabled);
        c.draw_text(
            &self.regular,
            if self.compositor_active {
                "active"
            } else if self.settings.compositor_enabled {
                "saved"
            } else {
                "off"
            },
            compositor_label_x,
            l.refresh_y + 23,
            11.0,
            if self.settings.compositor_enabled { MINT_DARK } else { MUTED },
        );

        // Brightness: current level on the left, slider, "+" step button on
        // the right (no end labels).
        draw_card(c, sx, l.bright_card_y, l.card_w, 0);
        c.draw_text(&self.bold, "Brightness", sx + 16, l.bright_y, 15.0, INK);
        c.draw_text(
            &self.bold,
            &format!("{}%", self.settings.brightness_percent),
            sx + 16,
            l.bar_y - 2,
            13.0,
            MINT_DARK,
        );
        c.draw_round_rect(l.bar_x, l.bar_y, l.bar_w, 12, 6, Color::rgba(225, 235, 238, 235));
        let fill_w = ((i32::from(self.settings.brightness_percent) - 10) * l.bar_w / 90).max(6);
        c.draw_round_rect(l.bar_x, l.bar_y, fill_w, 12, 6, Color::rgba(116, 213, 198, 220));
        let at_max = self.settings.brightness_percent >= 100;
        c.draw_round_rect(l.bright_plus_x, l.bar_y - 10, 34, 34, 9, Color::rgba(234, 244, 248, 220));
        c.draw_text_center(
            &self.bold,
            "+",
            l.bright_plus_x + 17,
            l.bar_y - 6,
            18.0,
            if at_max { MUTED } else { MINT_DARK },
        );

        // Sleep after: label left, stepper right.
        draw_card(c, sx, l.sleep_card_y, l.card_w, 0);
        c.draw_text(&self.bold, "Sleep after", sx + 16, l.sleep_y + 5, 15.0, INK);
        c.draw_round_rect(l.minus_x, l.sleep_y, 28, 28, 9, Color::rgba(234, 244, 248, 220));
        c.draw_text_center(&self.bold, "-", l.minus_x + 14, l.sleep_y + 2, 18.0, MINT_DARK);
        let sleep = if self.settings.sleep_after_secs == 0 {
            "never".to_string()
        } else if self.settings.sleep_after_secs % 60 == 0 {
            format!("{} min", self.settings.sleep_after_secs / 60)
        } else {
            format!("{} s", self.settings.sleep_after_secs)
        };
        c.draw_text_center(&self.bold, &sleep, (l.minus_x + 28 + l.plus_x) / 2, l.sleep_y + 5, 14.0, INK);
        c.draw_round_rect(l.plus_x, l.sleep_y, 28, 28, 9, Color::rgba(234, 244, 248, 220));
        c.draw_text_center(&self.bold, "+", l.plus_x + 14, l.sleep_y + 2, 18.0, MINT_DARK);
        let (track_x, track_w) = l.sleep_slider();
        c.draw_round_rect(track_x, l.sleep_slider_y - 4, track_w, 8, 4, Color::rgba(211, 225, 232, 200));
        let knob = sleep_slider_x(self.settings.sleep_after_secs, track_x, track_w);
        c.draw_round_rect(track_x, l.sleep_slider_y - 4, (knob - track_x).max(1), 8, 4, Color::rgba(116, 213, 198, 220));
        c.draw_circle(knob, l.sleep_slider_y, if self.settings.sleep_slider_dragging { 10 } else { 8 }, MINT_DARK);
        c.draw_circle(knob, l.sleep_slider_y, 4, Color::rgb(255, 255, 255));

        if let Some(status) = self.settings.display_status.as_deref() {
            let mut line = String::new();
            let mut y = l.status_y;
            for word in status.split_whitespace() {
                let next = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
                if !line.is_empty() && measure_text(&self.regular, &next, 11.5) > l.card_w - 26 {
                    c.draw_text(&self.regular, &line, sx + 12, y, 11.5, BLUE);
                    y += 15;
                    line = word.to_owned();
                } else { line = next; }
            }
            c.draw_text(&self.regular, &line, sx + 12, y, 11.5, BLUE);
        }

        if self.settings.display_dropdown_open {
            let kind = self.settings.display_selector;
            let menu = self.display_menu(&l);
            c.draw_round_rect(l.dd_x - 1, menu.y - 1, l.dd_w + 2, menu.height() + 3, 9, Color::rgb(175, 205, 211));
            c.draw_round_rect(l.dd_x, menu.y, l.dd_w, menu.height(), 8, Color::rgb(249, 253, 254));
            for row in 0..menu.count {
                let idx = menu.first + row;
                let y = menu.row_y(row);
                if idx == self.settings.display_cursor {
                    c.draw_round_rect(l.dd_x + 3, y, l.dd_w - 6, DISPLAY_LIST_ROW_H - 1, 6, Color::rgb(204, 239, 229));
                }
                let text = crate::settings_list::fit(&self.regular, &self.display_option(kind, idx), 13.0, l.dd_w - 20);
                c.draw_text(&self.regular, &text, l.dd_x + 10, y + 11, 13.0, INK);
            }
            if menu.paged {
                let y = menu.row_y(menu.count) + 11;
                c.draw_text(&self.bold, "‹ Prev", l.dd_x + 8, y, 12.0, MINT_DARK);
                c.draw_text_right(&self.bold, "Next ›", l.dd_x + l.dd_w - 8, y, 12.0, MINT_DARK);
            }
        }
    }

    pub(crate) fn display_option(&self, kind: DisplaySelector, idx: usize) -> String {
        match kind {
            DisplaySelector::Resolution => self.display_modes.get(idx).map(|m| {
                let mut text = format!("{} × {}", m.width, m.height);
                if let Some(hz) = m.refresh { text.push_str(&format!(" · {hz:.2} Hz")); }
                if m.current { text.push_str(" · active"); }
                text
            }).unwrap_or_else(|| "Unavailable".into()),
            DisplaySelector::Scale => format!("{}×", GDK_SCALE_CHOICES[idx]),
            DisplaySelector::Rotation => ROTATION_CHOICES[idx].1.into(),
        }
    }

    pub(crate) fn display_menu(&self, layout: &DisplayLayout) -> DisplayMenu {
        let kind = self.settings.display_selector;
        let total = match kind {
            DisplaySelector::Resolution => self.display_modes.len(),
            DisplaySelector::Scale => GDK_SCALE_CHOICES.len(),
            DisplaySelector::Rotation => ROTATION_CHOICES.len(),
        };
        layout.menu(kind, total, self.settings.display_cursor, i32::from(self.settings_geometry().3))
    }

    /// Which Aurora process runs the saver, shown only while it is on.
    pub(crate) fn power_saver_controller_label(&self) -> Option<String> {
        if !self.settings.auto_power_saver_enabled {
            return None;
        }
        if self.power_saver_controller.is_some() {
            return Some("controlled here".to_string());
        }
        Some(match power_saver_controller_pid(POWER_SAVER_CONTROLLER_LOCK) {
            Some(pid) => format!("controlled by PID {pid}"),
            None => "waiting for controller".to_string(),
        })
    }

    pub(crate) fn draw_power_tab(&self, c: &mut Canvas) {
        let sx = SIDEBAR_WIDTH + 24;
        c.draw_text(&self.bold, "Power", sx, 22, 24.0, INK);
        let gpu_estimate = self.metrics.gpu_usage.iter().any(|g| matches!(g.load, GpuLoad::VisibleEngines(_)));
        let selected_clock = matches!(self.metrics.cpu_mhz, Some(ClockRate::Selected(_)))
            || self.metrics.gpu_usage.iter().any(|g| matches!(g.clock_mhz, Some(ClockRate::Selected(_))));
        let hint = match (gpu_estimate, selected_clock) {
            (true, true) => "GPU* estimates visible engines. Set = driver-selected clock.",
            (true, false) => GPU_ESTIMATE_HINT,
            (false, true) => "Set = driver-selected clock.",
            (false, false) => "Battery mode and live resource pressure.",
        };
        let width = i32::from(c.width) - sx - 24;
        for (i, line) in crate::settings_list::wrapped(&self.regular, hint, width).iter().take(2).enumerate() {
            c.draw_text(&self.regular, line, sx, 52 + i as i32 * 15, 12.5, MUTED);
        }
        draw_card(c, sx, 86, i32::from(c.width) - sx - 12, 206);
        c.draw_text(&self.bold, "Auto power saver", sx + 16, 106, 15.0, INK);
        if let Some(label) = self.power_saver_controller_label() {
            let x = sx + 16 + measure_text(&self.bold, "Auto power saver", 15.0) + 10;
            c.draw_text(&self.regular, &label, x, 108, 11.5, MUTED);
        }
        let switch_x = i32::from(c.width) - 78;
        let switch_y = 98;
        if self.settings.auto_power_saver_enabled {
            c.draw_round_rect(
                switch_x,
                switch_y,
                40,
                24,
                12,
                Color::rgba(160, 238, 220, 210),
            );
            c.draw_circle(switch_x + 28, switch_y + 12, 8, Color::rgb(255, 255, 255));
        } else {
            c.draw_round_rect(
                switch_x,
                switch_y,
                40,
                24,
                12,
                Color::rgba(200, 200, 200, 180),
            );
            c.draw_circle(switch_x + 12, switch_y + 12, 8, Color::rgb(255, 255, 255));
        }
        let input_x = sx + 16;
        c.draw_round_rect(
            input_x,
            132,
            118,
            30,
            9,
            if self.settings.auto_power_saver_editing {
                Color::rgba(188, 224, 255, 245)
            } else if self.settings.auto_power_saver_enabled {
                Color::rgba(255, 255, 255, 190)
            } else {
                Color::rgba(235, 235, 235, 145)
            },
        );
        if self.settings.auto_power_saver_editing {
            c.draw_round_rect(input_x, 132, 118, 30, 9, Color::rgba(73, 156, 231, 45));
        }
        let minutes = if self.settings.auto_power_saver_editing {
            self.settings.auto_power_saver_input.as_str()
        } else {
            self.settings.auto_power_saver_input.as_str()
        };
        c.draw_text(
            &self.regular,
            if minutes.is_empty() { "0" } else { minutes },
            input_x + 14,
            140,
            14.0,
            if self.settings.auto_power_saver_enabled {
                INK
            } else {
                MUTED
            },
        );
        c.draw_text(&self.regular, "min", input_x + 72, 140, 13.0, MUTED);
        c.draw_text(
            &self.regular,
            "idle minutes before battery saver",
            input_x + 136,
            140,
            12.0,
            MUTED,
        );

        let slider_left = input_x;
        let slider_right = i32::from(c.width) - 40;
        let slider_width = slider_right - slider_left;
        let slider_y = 178;
        c.draw_round_rect(
            slider_left,
            slider_y,
            slider_width,
            8,
            4,
            Color::rgba(211, 225, 232, 190),
        );
        let thumb_x = auto_power_saver_slider_x(
            self.settings.auto_power_saver_minutes,
            slider_left,
            slider_width,
        );
        c.draw_round_rect(
            slider_left,
            slider_y,
            (thumb_x - slider_left).max(4),
            8,
            4,
            if self.settings.auto_power_saver_enabled {
                Color::rgba(116, 213, 198, 220)
            } else {
                Color::rgba(170, 190, 195, 180)
            },
        );
        c.draw_circle(
            thumb_x,
            slider_y + 4,
            if self.settings.auto_power_saver_slider_dragging { 7 } else { 6 },
            Color::rgb(255, 255, 255),
        );
        c.draw_text(&self.regular, "1", slider_left, 188, 10.0, MUTED);
        c.draw_text_right(&self.regular, "1000 min", slider_right, 188, 10.0, MUTED);

        c.draw_text(&self.bold, "Power profile", sx + 16, 205, 15.0, INK);
        let modes = [
            PowerMode::Saver,
            PowerMode::Balanced,
            PowerMode::Performance,
        ];
        for (idx, mode) in modes.iter().enumerate() {
            let y = 228 + idx as i32 * 22;
            let active = *mode == self.settings.power_mode;
            c.draw_round_rect(
                sx + 16,
                y - 5,
                i32::from(c.width) - sx - 58,
                21,
                8,
                if active {
                    Color::rgba(116, 213, 198, 95)
                } else {
                    Color::rgba(255, 255, 255, 118)
                },
            );
            c.draw_text(
                &self.regular,
                mode.label(),
                sx + 28,
                y,
                12.0,
                if active { MINT_DARK } else { INK },
            );
        }

        let columns = PowerColumns::new(i32::from(c.width), &self.bold);
        draw_card(c, sx, 304, columns.right - sx, 0);
        c.draw_text(&self.bold, "System", sx + 16, 318, 15.0, INK);
        let view = self.power_view();
        let rows = self.power_rows();
        let offset = (self.settings.scroll.max(0) as usize).min(view.max_offset(rows.len()));
        for (i, row) in rows.iter().skip(offset).take(view.rows).enumerate() {
            columns.draw(c, &self.regular, &self.bold, row, view.top + i as i32 * view.step);
        }
        view.rail(c, power_rail_x(i32::from(c.width)), offset, rows.len());
    }

    pub(crate) fn power_view(&self) -> crate::settings_list::Viewport {
        crate::settings_list::Viewport::new(346, i32::from(self.settings_geometry().3) - 8, 24)
    }

    pub(crate) fn power_rows(&self) -> Vec<PowerRow> {
        let m = &self.metrics;
        let columns = PowerColumns::new(i32::from(self.settings_geometry().2), &self.bold);
        let mut rows = columns.battery_rows(m.battery.as_ref(), &self.regular, &self.bold);

        rows.push(PowerRow::new("CPU", &m.cpu_model, m.cpu_mhz, format!("{:.0}%", m.cpu_usage)));
        if m.gpu_usage.is_empty() {
            let msg = if self.settings_cache.gpu_usage.is_none() { "Reading GPUs…" } else { "No GPU reported" };
            rows.push(PowerRow::new("GPU", msg, None, ""));
        }
        for gpu in &m.gpu_usage {
            rows.push(PowerRow::new(gpu.kind_label(), &gpu.name, gpu.clock_mhz, gpu.load.label()));
        }
        let percent = |used: u64, total: u64| if total == 0 { "Unavailable".into() } else { format!("{:.0}%", used as f64 * 100.0 / total as f64) };
        rows.push(PowerRow::new("RAM", format!("{} / {}", format_gb(m.ram_used_kb), format_gb(m.ram_total_kb)), None, percent(m.ram_used_kb, m.ram_total_kb)));
        for zram in [true, false] {
            let label = if zram { "Zram" } else { "Swap" };
            if !m.swaps.iter().any(|s| s.zram == zram) {
                rows.push(PowerRow::new(label, "Off", None, ""));
            }
            for area in m.swaps.iter().filter(|s| s.zram == zram) {
                let mut value = format!("{} · {} / {}", area.path.trim_start_matches("/dev/"), format_swap_size(area.used_kb), format_swap_size(area.size_kb));
                if let Some(algo) = &area.zram_algorithm { value.push_str(&format!(" · {algo}")); }
                if let Some(kb) = area.zram_ram_kb { value.push_str(&format!(" · {} in RAM", format_swap_size(kb))); }
                rows.push(PowerRow::new(label, value, None, percent(area.used_kb, area.size_kb)));
            }
        }
        rows
    }

    fn wallpaper_view(&self) -> crate::settings_list::Viewport {
        crate::settings_list::Viewport::new(88, i32::from(self.settings_geometry().3) - 8, WALLPAPER_ROW_H)
    }

    pub(crate) fn wallpaper_scroll_max(&self) -> i32 {
        self.wallpaper_view().max_offset(WALLPAPERS.len()) as i32
    }

    /// The wallpaper whose card covers `y`, allowing for scrolling.
    pub(crate) fn wallpaper_at(&self, y: i32) -> Option<usize> {
        let first = self.settings.scroll.clamp(0, self.wallpaper_scroll_max()) as usize;
        self.wallpaper_view().hit(first, WALLPAPERS.len(), y)
    }

    /// `settings.scroll` counts whole cards on this tab.
    pub(crate) fn draw_wallpaper_tab(&self, c: &mut Canvas) {
        let sx = SIDEBAR_WIDTH + 24;
        let right = i32::from(c.width) - 24;
        c.draw_text(&self.bold, "Wallpaper", sx, 22, 24.0, INK);
        c.draw_text(&self.regular, "Used on this display only.", sx, 54, 13.0, MUTED);
        let view = self.wallpaper_view();
        let max = self.wallpaper_scroll_max();
        let first = self.settings.scroll.clamp(0, max) as usize;
        for (slot, (idx, asset)) in WALLPAPERS.iter().enumerate().skip(first).take(view.rows).enumerate() {
            let y = view.top + slot as i32 * WALLPAPER_ROW_H;
            let current = idx == self.wallpaper_index;
            if slot > 0 {
                draw_card(c, sx, y, right - sx - 12, 0);
            }
            let (px, py) = (sx + 6, y + 9);
            if current {
                c.draw_round_rect(px - 3, py - 3, WALLPAPER_PREVIEW.0 + 6, WALLPAPER_PREVIEW.1 + 6, 6, MINT_DARK);
            }
            if let Some(preview) = self.wallpaper_previews.get(idx).and_then(Option::as_ref) {
                paint_bgr_pixels(c, preview, px, py, WALLPAPER_PREVIEW.0, WALLPAPER_PREVIEW.1);
            } else {
                c.draw_round_rect(px, py, WALLPAPER_PREVIEW.0, WALLPAPER_PREVIEW.1, 6, Color::rgba(211, 225, 232, 170));
            }
            let text_x = px + WALLPAPER_PREVIEW.0 + 18;
            c.draw_text(&self.bold, asset.name, text_x, y + 22, 15.0, INK);
            let (label, color) = if current { ("Current wallpaper", MINT_DARK) } else { ("Tap to apply", MUTED) };
            c.draw_text(&self.regular, label, text_x, y + 46, 12.0, color);
        }
        if max > 0 {
            let track = view.rows as i32 * WALLPAPER_ROW_H;
            let thumb = track * view.rows as i32 / WALLPAPERS.len() as i32;
            c.draw_round_rect(right - 6, view.top, 4, track, 2, Color::rgba(77, 99, 111, 50));
            c.draw_round_rect(right - 6, view.top + (track - thumb) * first as i32 / max, 4, thumb, 2, MINT_DARK);
        }
    }

    /// Decodes missing previews on a worker thread, so opening the tab never
    /// waits for full-size images.
    pub(crate) fn request_wallpaper_previews(&mut self) {
        if self.wallpaper_previews_rx.is_some() || self.wallpaper_previews.iter().all(Option::is_some) {
            return;
        }
        let missing: Vec<usize> = (0..WALLPAPERS.len()).filter(|&i| self.wallpaper_previews[i].is_none()).collect();
        let (tx, rx) = mpsc::channel();
        self.wallpaper_previews_rx = Some(rx);
        thread::spawn(move || {
            for idx in missing {
                let (w, h) = WALLPAPER_PREVIEW;
                let pixels = render_asset_preview_pixels(WALLPAPERS[idx].bytes, w as _, h as _).unwrap_or_default();
                if tx.send((idx, pixels)).is_err() {
                    return;
                }
            }
        });
    }

    pub(crate) fn poll_wallpaper_previews(&mut self) -> AnyResult<bool> {
        let Some(rx) = self.wallpaper_previews_rx.as_ref() else { return Ok(false) };
        let mut changed = false;
        loop {
            match rx.try_recv() {
                Ok((idx, pixels)) => {
                    self.wallpaper_previews[idx] = Some(pixels);
                    changed = true;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.wallpaper_previews_rx = None;
                    break;
                }
            }
        }
        if changed && self.settings_visible && self.settings.tab == SettingsTab::Wallpaper {
            self.redraw_settings()?;
        }
        Ok(changed)
    }

    pub(crate) fn draw_audio_tab(&self, c: &mut Canvas) {
        let sx = SIDEBAR_WIDTH + 24;
        c.draw_text(&self.bold, "Audio", sx, 22, 24.0, INK);
        draw_card(c, sx, 86, i32::from(c.width) - sx - 24, 112);
        c.draw_text(&self.bold, "Volume", sx + 16, 106, 15.0, INK);
        let loaded = self.settings_cache.audio_volume.is_some();
        let volume = self.settings_cache.audio_volume.flatten();
        let volume_pct = volume.unwrap_or(0);
        let bar_w = 230;
        c.draw_round_rect(sx + 16, 142, bar_w, 10, 5, Color::rgba(211, 225, 232, 170));
        c.draw_round_rect(
            sx + 16,
            142,
            bar_w * i32::from(volume_pct) / 100,
            10,
            5,
            Color::rgba(116, 213, 198, 210),
        );
        c.draw_text(
            &self.regular,
            &volume.map(|pct| if self.settings_cache.audio_muted { format!("{pct}% · muted") } else { format!("{pct}%") }).unwrap_or_else(|| {
                if loaded {
                    "unavailable".to_string()
                } else {
                    "loading...".to_string()
                }
            }),
            sx + 262,
            136,
            15.0,
            INK,
        );
        if let Some(status) = self.settings.audio_status.as_deref() {
            c.draw_text(
                &self.regular,
                &compact(status, 52),
                sx + 16,
                166,
                11.0,
                BLUE,
            );
        }
        let card_w = i32::from(c.width) - sx - 24;
        draw_card(c, sx, 220, card_w, 150);
        c.draw_text(&self.bold, "Output device", sx + 16, 240, 15.0, INK);
        let outputs_loaded = self.settings_cache.audio_outputs.is_some();
        let outputs = self
            .settings_cache
            .audio_outputs
            .clone()
            .unwrap_or_default();
        if outputs.is_empty() {
            c.draw_text(
                &self.regular,
                if outputs_loaded {
                    "No output devices found"
                } else {
                    "Loading audio devices..."
                },
                sx + 16,
                272,
                12.0,
                MUTED,
            );
        }
        for (idx, dev) in outputs.iter().take(3).enumerate() {
            let row_y = 260 + idx as i32 * 30;
            if dev.is_default {
                c.draw_round_rect(
                    sx + 12,
                    row_y - 3,
                    card_w - 24,
                    24,
                    6,
                    Color::rgba(116, 213, 198, 120),
                );
            }
            c.draw_text(
                &self.regular,
                &compact(&dev.label, 45),
                sx + 18,
                row_y + 4,
                12.0,
                INK,
            );
            if dev.is_default {
                c.draw_text(
                    &self.bold,
                    "default",
                    sx + card_w - 76,
                    row_y + 4,
                    11.0,
                    BLUE,
                );
            }
        }
        draw_card(c, sx, 392, card_w, 108);
        c.draw_text(&self.bold, "Input device", sx + 16, 412, 15.0, INK);
        let inputs_loaded = self.settings_cache.audio_inputs.is_some();
        let inputs = self
            .settings_cache
            .audio_inputs
            .clone()
            .unwrap_or_default();
        if inputs.is_empty() {
            c.draw_text(
                &self.regular,
                if inputs_loaded {
                    "No input devices found"
                } else {
                    "Loading audio devices..."
                },
                sx + 16,
                444,
                12.0,
                MUTED,
            );
        }
        for (idx, dev) in inputs.iter().take(2).enumerate() {
            let row_y = 432 + idx as i32 * 30;
            if dev.is_default {
                c.draw_round_rect(
                    sx + 12,
                    row_y - 3,
                    card_w - 24,
                    24,
                    6,
                    Color::rgba(116, 213, 198, 120),
                );
            }
            c.draw_text(
                &self.regular,
                &compact(&dev.label, 45),
                sx + 18,
                row_y + 4,
                12.0,
                INK,
            );
            if dev.is_default {
                c.draw_text(
                    &self.bold,
                    "default",
                    sx + card_w - 76,
                    row_y + 4,
                    11.0,
                    BLUE,
                );
            }
        }
    }

    pub(crate) fn draw_network_tab(&self, c: &mut Canvas) {
        let g = self.wifi_layout();
        let sx = SIDEBAR_WIDTH + 24;
        let card_w = i32::from(c.width) - sx - 24;
        c.draw_text(&self.bold, "Network", sx, 22, 24.0, INK);
        self.draw_network_restart_button(c);
        c.draw_text(
            &self.regular,
            "Wired and Wi-Fi interfaces.",
            sx,
            54,
            13.0,
            MUTED,
        );
        draw_card(c, sx, 86, card_w, 58 + 24 * g.status_rows as i32);
        c.draw_text(&self.bold, "Current status", sx + 16, 106, 15.0, INK);
        // Total throughput sits in the header: sparklines, then the totals on the right.
        let totals = format!("Down {}  Up {}", format_bps(self.metrics.net_rx_bps), format_bps(self.metrics.net_tx_bps));
        let left = sx + 28 + measure_text(&self.bold, "Current status", 15.0);
        // The figures change width; the graphs should not move with them.
        let totals_w = measure_text(&self.regular, &totals, 12.0).max(measure_text(&self.regular, "Down 888.8 KB/s  Up 888.8 KB/s", 12.0));
        let spark_span = sx + card_w - 16 - totals_w - 12 - left;
        if spark_span >= 80 {
            let w = (spark_span - 12) / 2;
            draw_sparkline(c, left, 96, w, 20, self.metrics.net_rx_bps, BLUE);
            draw_sparkline(c, left + w + 12, 96, w, 20, self.metrics.net_tx_bps, MINT_DARK);
        }
        c.draw_text_right(&self.regular, &totals, sx + card_w - 16, 108, 12.0, INK);

        // Scroll exactly with step 24 matching line spacing!
        let start = (self.settings.scroll / 24).max(0) as usize;
        let details_loaded = self.settings_cache.network_details.is_some();
        let details = self
            .settings_cache
            .network_details
            .clone()
            .unwrap_or_default();
        if !details_loaded {
            c.draw_text(
                &self.regular,
                "Loading network status...",
                sx + 16,
                134,
                13.0,
                MUTED,
            );
        }
        for (idx, line) in details.iter().skip(start).take(g.status_rows).enumerate() {
            let y = 134 + idx as i32 * 24;
            c.draw_text(
                &self.regular,
                &compact(line, 44),
                sx + 16,
                y,
                13.0,
                if line.contains("  up  ") { INK } else { MUTED },
            );
            // Live speed of this interface, right-aligned on its row.
            let nic = line.split_whitespace().next().unwrap_or("");
            if let Some((_, rx, tx)) = self.metrics.nic_rates.iter().find(|(name, _, _)| name == nic) {
                c.draw_text_right(
                    &self.regular,
                    &format!("Down {}  Up {}", format_bps(*rx), format_bps(*tx)),
                    sx + card_w - 16,
                    y,
                    12.0,
                    MUTED,
                );
            }
        }

        draw_card(c, sx, g.card_y, card_w, i32::from(c.height) - g.card_y - 17);
        c.draw_text(&self.bold, "Wi-Fi", sx + 16, g.card_y + 20, 15.0, INK);

        let connected_wifi = self.settings.wifi_connected.clone().flatten();
        let wifi_enabled = self.settings.wifi_radio_enabled.unwrap_or(true);
        let disconnect_color = if connected_wifi.is_some() {
            INK
        } else {
            Color::rgba(120, 120, 120, 170)
        };

        c.draw_round_rect(sx + 75, g.card_y + 15, 58, 24, 7, Color::rgba(234, 244, 248, 220));
        c.draw_text_center(&self.bold, "Refresh", sx + 104, g.card_y + 23, 10.0, MINT_DARK);
        c.draw_round_rect(sx + 141, g.card_y + 15, 78, 24, 7, Color::rgba(234, 244, 248, 220));
        c.draw_text_center(
            &self.bold,
            "Disconnect",
            sx + 180,
            g.card_y + 23,
            10.0,
            disconnect_color,
        );

        // Beautiful Premium 40x24 Sliding On/Off Switch
        let tx = sx + 227;
        let ty = g.card_y + 15;
        if wifi_enabled {
            c.draw_round_rect(tx, ty, 40, 24, 12, Color::rgba(160, 238, 220, 200));
            c.draw_circle(tx + 28, ty + 12, 8, Color::rgb(255, 255, 255));
        } else {
            c.draw_round_rect(tx, ty, 40, 24, 12, Color::rgba(200, 200, 200, 180));
            c.draw_circle(tx + 12, ty + 12, 8, Color::rgb(255, 255, 255));
        }

        let list_start_y = g.list.top + 4;
        if let Some(wifi) = connected_wifi.as_ref() {
            c.draw_text(&self.bold, "Connected", sx + 16, g.card_y + 44, 11.0, MINT_DARK);
            c.draw_text(
                &self.bold,
                &compact(&wifi.ssid, 44),
                sx + 16,
                g.card_y + 60,
                13.0,
                INK,
            );
            c.draw_text(
                &self.regular,
                wifi.ip.as_deref().unwrap_or("no ip"),
                sx + 16,
                g.card_y + 76,
                12.0,
                MUTED,
            );
        } else {
            c.draw_text(&self.regular, "Not connected", sx + 16, g.card_y + 44, 12.0, MUTED);
        }

        let status_y = list_start_y - 22;
        if let Some(status) = self.settings.wifi_status.as_deref() {
            c.draw_text(
                &self.regular,
                &compact(status, 54),
                sx + 16,
                status_y,
                11.0,
                BLUE,
            );
        } else {
            c.draw_text(
                &self.regular,
                "Click Refresh to scan nearby Wi-Fi networks",
                sx + 16,
                status_y,
                11.0,
                MUTED,
            );
        }

        if self.settings.wifi_disconnect_confirm {
            c.draw_round_rect(
                sx + 12,
                list_start_y,
                card_w - 24,
                44,
                8,
                Color::rgba(255, 255, 255, 210),
            );
            c.draw_text(
                &self.bold,
                "Disconnect current Wi-Fi?",
                sx + 24,
                list_start_y + 26,
                13.0,
                INK,
            );
            c.draw_round_rect(
                sx + card_w - 194,
                list_start_y + 8,
                76,
                28,
                7,
                Color::rgba(211, 225, 232, 170),
            );
            c.draw_text_center(
                &self.bold,
                "Cancel",
                sx + card_w - 156,
                list_start_y + 26,
                11.0,
                INK,
            );
            c.draw_round_rect(
                sx + card_w - 108,
                list_start_y + 8,
                88,
                28,
                7,
                Color::rgba(241, 126, 135, 150),
            );
            c.draw_text_center(
                &self.bold,
                "Disconnect",
                sx + card_w - 64,
                list_start_y + 26,
                11.0,
                Color::rgb(160, 58, 68),
            );
            return;
        }

        if self.settings.wifi_networks.is_empty() {
            c.draw_text(
                &self.regular,
                "No Wi-Fi networks found",
                sx + 16,
                list_start_y + 10,
                13.0,
                MUTED,
            );
        } else {
            for (idx, network) in self
                .settings
                .wifi_networks
                .iter()
                .skip(self.settings.wifi_scroll.min(g.list.max_offset(self.settings.wifi_networks.len())))
                .take(g.list.rows)
                .enumerate()
            {
                let y = list_start_y + idx as i32 * 24;
                let selected = self
                    .settings
                    .wifi_selected
                    .as_deref()
                    .is_some_and(|ssid| ssid == network.ssid);
                if selected {
                    c.draw_round_rect(
                        sx + 12,
                        y - 4, // Perfectly centers text inside the 22px high overlay
                        card_w - 24,
                        22,
                        7,
                        Color::rgba(160, 238, 220, 92),
                    );
                }
                c.draw_text(
                    &self.regular,
                    &compact(&network.ssid, 48),
                    sx + 18,
                    y,
                    13.0,
                    if selected { MINT_DARK } else { INK },
                );
            }
        }

        g.list.rail(c, sx + card_w - 10, self.settings.wifi_scroll, self.settings.wifi_networks.len());

        if let Some(ssid) = self.settings.wifi_selected.as_deref() {
            c.draw_text(
                &self.bold,
                &compact(&format!("Password for {ssid}"), 42),
                sx + 16,
                g.password_y - 19,
                13.0,
                INK,
            );
            let input_x = sx + 16;
            let button_w = 34; // 34x34 icon button
            let gap = 12;
            let input_w = (card_w - 32 - button_w - gap).max(132);
            let input_y = g.password_y;
            c.draw_round_rect(
                input_x,
                input_y,
                input_w,
                34,
                7,
                if self.settings.wifi_password_editing {
                    Color::rgba(255, 255, 255, 220)
                } else {
                    Color::rgba(255, 255, 255, 145)
                },
            );
            c.draw_rect(input_x + 8, input_y + 33, input_w - 16, 1, CARD_LINE);
            let shown = if self.settings.wifi_password.is_empty() {
                "enter password".to_string()
            } else {
                password_mask(self.settings.wifi_password.chars().count())
            };

            // Text y = input_y + 10 is perfectly vertically centered (top of bounding box)
            c.draw_text(
                &self.regular,
                &compact(&shown, 38),
                input_x + 12,
                input_y + 10,
                13.0,
                if self.settings.wifi_password.is_empty() {
                    MUTED
                } else {
                    INK
                },
            );

            let button_x = input_x + input_w + gap;
            c.draw_round_rect(
                button_x,
                input_y,
                button_w,
                34,
                7,
                Color::rgba(160, 238, 220, 170),
            );

            // Draw Connect icon arrow centered vertically and horizontally
            let cx = button_x + 17;
            let cy = input_y + 17;
            c.draw_line(cx - 6, cy, cx + 6, cy, 2, MINT_DARK);
            c.draw_line(cx + 6, cy, cx + 2, cy - 4, 2, MINT_DARK);
            c.draw_line(cx + 6, cy, cx + 2, cy + 4, 2, MINT_DARK);
        }
    }

    pub(crate) fn draw_bluetooth_tab(&self, c: &mut Canvas) {
        let sx = SIDEBAR_WIDTH + 24;
        c.draw_text(&self.bold, "Bluetooth", sx, 22, 24.0, INK);
        draw_card(c, sx, 86, i32::from(c.width) - sx - 24, 116);
        c.draw_text(&self.bold, "Connected devices", sx + 16, 106, 15.0, INK);
        let devices_loaded = self.settings_cache.bluetooth_devices.is_some();
        let devices = self
            .settings_cache
            .bluetooth_devices
            .clone()
            .unwrap_or_default();
        if devices.is_empty() {
            c.draw_text(
                &self.regular,
                if devices_loaded {
                    "No connected devices"
                } else {
                    "Loading bluetooth devices..."
                },
                sx + 16,
                140,
                12.0,
                MUTED,
            );
        } else {
            for (idx, dev) in devices.iter().take(3).enumerate() {
                c.draw_text(
                    &self.regular,
                    &compact(dev, 50),
                    sx + 16,
                    140 + idx as i32 * 26,
                    12.0,
                    INK,
                );
            }
        }
        draw_card(c, sx, 224, i32::from(c.width) - sx - 24, 76);
        c.draw_text(&self.bold, "Add device", sx + 16, 246, 15.0, INK);
        c.draw_text(
            &self.regular,
            "Click to open bluetoothctl pairing helper",
            sx + 16,
            274,
            12.0,
            MUTED,
        );
    }

    pub(crate) fn draw_apps_tab(&self, c: &mut Canvas) {
        let sx = SIDEBAR_WIDTH + 24;
        let card_w = i32::from(c.width) - sx - 24;
        c.draw_text(&self.bold, "Apps", sx, 22, 24.0, INK);
        c.draw_text(
            &self.regular,
            "Choose default applications for this desktop.",
            sx,
            54,
            12.0,
            MUTED,
        );

        let kinds = [
            DefaultAppKind::Terminal,
            DefaultAppKind::Browser,
            DefaultAppKind::Photo,
            DefaultAppKind::Video,
        ];
        for (idx, kind) in kinds.iter().enumerate() {
            let x = sx + idx as i32 * ((card_w - 6) / 4);
            let w = (card_w - 12) / 4;
            c.draw_round_rect(
                x,
                84,
                w,
                34,
                8,
                if *kind == self.settings.app_kind {
                    Color::rgba(116, 213, 198, 95)
                } else {
                    Color::rgba(255, 255, 255, 118)
                },
            );
            c.draw_text_center(
                &self.bold,
                kind.label(),
                x + w / 2,
                94,
                11.0,
                if *kind == self.settings.app_kind {
                    MINT_DARK
                } else {
                    INK
                },
            );
        }

        draw_card(c, sx, 132, card_w, 234);
        c.draw_text(&self.bold, "Default apps", sx + 16, 151, 14.0, INK);
        c.draw_text(
            &self.regular,
            &format!("Choose default {}", self.settings.app_kind.label()),
            sx + 28 + measure_text(&self.bold, "Default apps", 14.0),
            152,
            11.0,
            MUTED,
        );
        let selected = self.selected_app_command(self.settings.app_kind);
        let apps = self.available_apps(self.settings.app_kind);
        let start = (self.settings.scroll / 29).max(0) as usize;
        if apps.is_empty() {
            c.draw_text(
                &self.regular,
                "No installed applications found.",
                sx + 16,
                185,
                12.0,
                MUTED,
            );
        }
        for (idx, app) in apps.iter().skip(start).take(6).enumerate() {
            let y = 180 + idx as i32 * 29;
            let active = selected == app.command;
            c.draw_round_rect(
                sx + 14,
                y - 5,
                card_w - 28,
                24,
                8,
                if active {
                    Color::rgba(116, 213, 198, 95)
                } else {
                    Color::rgba(255, 255, 255, 118)
                },
            );
            c.draw_text(
                &self.regular,
                &compact(&app.name, 46),
                sx + 25,
                y,
                12.0,
                if active { MINT_DARK } else { INK },
            );
        }
        if apps.len() > 6 {
            c.draw_text(
                &self.regular,
                "Scroll to see more default apps",
                sx + card_w - 192,
                151,
                10.0,
                MUTED,
            );
        }

        if self.settings.app_kind == DefaultAppKind::Terminal {
            draw_card(c, sx, 382, card_w, 104);
            c.draw_text(
                &self.bold,
                "Custom terminal command",
                sx + 16,
                399,
                14.0,
                INK,
            );
            c.draw_round_rect(
                sx + 14,
                426,
                card_w - 28,
                32,
                9,
                if self.settings.terminal_editing {
                    Color::rgba(116, 213, 198, 95)
                } else {
                    Color::rgba(224, 236, 242, 170)
                },
            );
            let shown = if self.settings.terminal_command.is_empty() {
                "Click and type a command; Enter saves and launches"
            } else {
                self.settings.terminal_command.as_str()
            };
            c.draw_text(&self.regular, &compact(shown, 52), sx + 25, 435, 12.0, INK);
        }
        if let Some(status) = self.settings.app_status.as_ref() {
            c.draw_text(
                &self.regular,
                &compact(status, 64),
                sx + 16,
                506,
                12.0,
                MINT_DARK,
            );
        }
    }


}

/// Row height of the open resolution dropdown.
pub(crate) const DISPLAY_LIST_ROW_H: i32 = 38;

pub(crate) const WALLPAPER_ROW_H: i32 = 98;
pub(crate) const WALLPAPER_PREVIEW: (i32, i32) = (128, 80);

/// Multitask tab: the topbar icon grid (two columns, four rows).
pub(crate) const MULTITASK_ICONS_CARD_Y: i32 = 232;
pub(crate) const MULTITASK_ROW_Y: i32 = MULTITASK_ICONS_CARD_Y + 60;
pub(crate) const MULTITASK_ROW_H: i32 = 40;

/// Labels and current state of the topbar icon switches, in grid order.
pub(crate) fn multitask_icon_items(icons: TopbarIcons) -> [(&'static str, bool); 7] {
    [
        ("Keyboard", icons.keyboard),
        ("Clipboard", icons.clipboard),
        ("Screenshot", icons.screenshot),
        ("Recording", icons.recording),
        ("Display", icons.display),
        ("Audio", icons.audio),
        ("Wi-Fi", icons.wifi),
    ]
}

pub(crate) const DISPLAY_PAGE_ROWS: usize = 7;

pub(crate) const SELECT_H: i32 = 38;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum DisplaySelector {
    #[default]
    Resolution,
    Scale,
    Rotation,
}

impl DisplaySelector {
    pub(crate) const ALL: [Self; 3] = [Self::Resolution, Self::Scale, Self::Rotation];
    pub(crate) fn y(self) -> i32 {
        match self { Self::Resolution => 156, Self::Scale => 204, Self::Rotation => 266 }
    }
    fn label(self) -> &'static str {
        match self { Self::Resolution => "Resolution", Self::Scale => "Scale", Self::Rotation => "Rotation" }
    }
}

pub(crate) struct DisplayMenu {
    pub(crate) y: i32,
    pub(crate) first: usize,
    pub(crate) count: usize,
    pub(crate) total: usize,
    pub(crate) page_size: usize,
    pub(crate) paged: bool,
}
impl DisplayMenu {
    fn height(&self) -> i32 { 8 + (self.count + usize::from(self.paged)) as i32 * DISPLAY_LIST_ROW_H }
    fn row_y(&self, row: usize) -> i32 { self.y + 4 + row as i32 * DISPLAY_LIST_ROW_H }
    pub(crate) fn hit(&self, y: i32) -> Option<usize> {
        (self.row_y(0)..self.y + self.height() - 4).contains(&y)
            .then(|| ((y - self.row_y(0)) / DISPLAY_LIST_ROW_H) as usize)
    }
}

pub(crate) struct DisplayLayout {
    pub(crate) card_w: i32,
    pub(crate) dd_x: i32,
    pub(crate) dd_w: i32,
    pub(crate) switch_x: i32,
    pub(crate) refresh_card_y: i32,
    pub(crate) refresh_y: i32,
    pub(crate) bright_card_y: i32,
    pub(crate) bright_y: i32,
    pub(crate) bar_x: i32,
    pub(crate) bar_y: i32,
    pub(crate) bar_w: i32,
    pub(crate) bright_plus_x: i32,
    pub(crate) sleep_card_y: i32,
    pub(crate) sleep_y: i32,
    pub(crate) minus_x: i32,
    pub(crate) plus_x: i32,
    pub(crate) sleep_slider_y: i32,
    pub(crate) status_y: i32,
}

impl DisplayLayout {
    pub(crate) fn new(width: i32) -> Self {
        let sx = SIDEBAR_WIDTH + 24;
        let right = width - 30;
        let card_w = width - sx - 24;
        let dd_x = sx + (card_w / 3).clamp(75, 130);
        Self {
            card_w, dd_x, dd_w: (right - dd_x).max(1),
            switch_x: right - 40, refresh_card_y: 331, refresh_y: 342,
            bright_card_y: 54, bright_y: 64, bar_x: sx + 63, bar_y: 89,
            bar_w: (right - 45 - (sx + 63)).max(1), bright_plus_x: right - 34,
            sleep_card_y: 387, sleep_y: 398, minus_x: right - 130,
            plus_x: right - 28, sleep_slider_y: 444, status_y: 470,
        }
    }

    /// Left edge and width of the "Sleep after" slider track.
    pub(crate) fn sleep_slider(&self) -> (i32, i32) {
        let left = SIDEBAR_WIDTH + 24 + 26;
        (left, (self.plus_x + 18 - left).max(1))
    }

    pub(crate) fn output_w(&self) -> i32 { (self.card_w - 145).max(1) }
    pub(crate) fn layout_button(&self, i: i32) -> (i32, i32) {
        (SIDEBAR_WIDTH + 24 + self.output_w() + 7 + i * 69, 64)
    }

    pub(crate) fn menu(&self, kind: DisplaySelector, total: usize, cursor: usize, height: i32) -> DisplayMenu {
        let room = ((height - 20) / DISPLAY_LIST_ROW_H).max(2) as usize;
        let page_size = if total > room { room - 1 } else { room }.clamp(1, DISPLAY_PAGE_ROWS);
        let first = cursor.min(total.saturating_sub(1)) / page_size * page_size;
        let mut menu = DisplayMenu { y: 0, total, first, count: (total - first).min(page_size), page_size, paged: total > page_size };
        let below = kind.y() + SELECT_H + 3;
        let above = kind.y() - 3 - menu.height();
        menu.y = if below + menu.height() <= height - 4 { below } else if above >= 4 { above }
            else { (height - 4 - menu.height()).max(4) };
        menu
    }
}

/// Settings on/off switch (40x24), as used by the compositor toggle.
pub(crate) fn draw_switch(c: &mut Canvas, x: i32, y: i32, on: bool) {
    if on {
        c.draw_round_rect(x, y, 40, 24, 12, Color::rgba(160, 238, 220, 210));
        c.draw_circle(x + 28, y + 12, 8, Color::rgb(255, 255, 255));
    } else {
        c.draw_round_rect(x, y, 40, 24, 12, Color::rgba(200, 200, 200, 180));
        c.draw_circle(x + 12, y + 12, 8, Color::rgb(255, 255, 255));
    }
}

/// Small dropdown chevron centred at (cx, cy); points up when open.
pub(crate) fn draw_chevron(c: &mut Canvas, cx: i32, cy: i32, up: bool, color: Color) {
    // Keep the 9x5 footprint and blend across one physical pixel at each 45° edge.
    let scale = c.s * std::f32::consts::FRAC_1_SQRT_2;
    c.shade(cx - 4, cy - 2, cx + 5, cy + 3, color, |x, y| {
        let dx = (x - cx as f32).abs();
        let dy = if up { cy as f32 - y } else { y - cy as f32 };
        0.5 + (2.5 - dy - dx) * scale
    });
}

#[cfg(test)]
#[test]
fn dropdown_chevrons_have_smooth_edges_and_mirror_when_open() {
    for scale in [1u16, 2] {
        let (pw, ph) = (11 * scale, 7 * scale);
        let stride = usize::from(pw) * 4;
        let render = |up| {
            let mut c = Canvas {
                width: 11, height: 7, pw, ph, s: f32::from(scale),
                data: vec![255; stride * usize::from(ph)], gray: false,
            };
            draw_chevron(&mut c, 5, 3, up, Color::rgb(0, 0, 0));
            c.data
        };
        let down = render(false);
        let up = render(true);
        assert!(down.chunks_exact(4).any(|p| p[0] > 0 && p[0] < 255));
        assert!(down.chunks_exact(stride).eq(up.chunks_exact(stride).rev()));
    }
}

#[cfg(test)]
mod power_column_tests {
    use super::*;

    // Exercise the actual row renderer with the bundled fonts at each physical scale.
    fn render(row: &PowerRow, width: u16, scale: u16) -> Canvas {
        let regular = Font::try_from_bytes(FONT_REGULAR).unwrap();
        let bold = Font::try_from_bytes(FONT_BOLD).unwrap();
        let pw = width * scale;
        let ph = 24 * scale;
        let mut c = Canvas {
            width, height: 24, pw, ph, s: f32::from(scale), data: vec![255; usize::from(pw) * usize::from(ph) * 4],
            gray: false, exact_text: true, clip: (0, i32::from(ph)),
        };
        PowerColumns::new(i32::from(width), &bold).draw(&mut c, &regular, &bold, row, 2);
        c
    }

    // Sorted positions of painted physical pixels in a horizontal interval.
    fn ink(c: &Canvas, left: i32, right: i32) -> Vec<(i32, i32)> {
        let mut painted = Vec::new();
        for x in left..right {
            for y in 0..i32::from(c.ph) {
                let index = 4 * (y as usize * usize::from(c.pw) + x as usize);
                if c.data[index] < 250 { painted.push((x, y)); }
            }
        }
        painted
    }

    #[test]
    fn clock_load_and_battery_keep_their_pixel_columns() {
        let bold = Font::try_from_bytes(FONT_BOLD).unwrap();
        for width in [320u16, 432, 600] {
            for scale in [1u16, 2] {
                let columns = PowerColumns::new(i32::from(width), &bold);
                let split = (columns.clock_right + POWER_COLUMN_GAP / 2) * i32::from(scale);
                let end = i32::from(width * scale);
                let draw = |mhz, load| render(&PowerRow::new("", "", mhz, load), width, scale);
                let cpu = draw(Some(ClockRate::Observed(999)), "1%");
                let clock = ink(&cpu, 0, split);
                let load = ink(&cpu, split, end);
                assert!(!clock.is_empty() && !load.is_empty());
                for state in ["10%", "100%", "Sleeping", "Unavailable"] {
                    let rendered = draw(Some(ClockRate::Observed(999)), state);
                    assert_eq!(clock, ink(&rendered, 0, split));
                    let status = ink(&rendered, split, end);
                    assert!(status[0].0 - clock.last().unwrap().0 >= POWER_COLUMN_GAP * i32::from(scale));
                }
                let selected = draw(Some(ClockRate::Selected(1000)), "1%");
                assert_eq!(ink(&selected, split, end), load);
                let selected_ink = ink(&selected, 0, split);
                assert!(selected_ink[0].0 < clock[0].0);
                assert!(load[0].0 - selected_ink.last().unwrap().0 >= POWER_COLUMN_GAP * i32::from(scale));
                let four_digits = draw(Some(ClockRate::Observed(1000)), "1%");
                let longer_clock = ink(&four_digits, 0, split);
                assert!(longer_clock[0].0 < clock[0].0);
                assert!((longer_clock.last().unwrap().0 - clock.last().unwrap().0).abs() <= i32::from(scale));
                assert_eq!(ink(&four_digits, split, end), load);

                let watts = draw(None, "14.7 W");
                let edge = ink(&watts, split, end).last().unwrap().0;
                assert!((edge - load.last().unwrap().0).abs() <= 2 * i32::from(scale));
                assert!((14 * i32::from(scale)..=17 * i32::from(scale)).contains(&(end - edge)));
                let long_name = render(&PowerRow::new("CPU", "Intel processor with a long model name", Some(ClockRate::Observed(1000)), "100%"), width, scale);
                let gap_start = longer_clock[0].0 - (POWER_COLUMN_GAP - 2) * i32::from(scale);
                assert!(ink(&long_name, gap_start, longer_clock[0].0).is_empty());
            }
        }
    }

    #[test]
    fn two_battery_scrollbar_only_handles_the_empty_gutter_when_needed() {
        let regular = Font::try_from_bytes(FONT_REGULAR).unwrap();
        let bold = Font::try_from_bytes(FONT_BOLD).unwrap();
        let width = i32::from(SETTINGS_MIN_WIDTH);
        let columns = PowerColumns::new(width, &bold);
        let packs = BatteryStatus { readings: vec![
            BatteryReading { description: "Plugged in · BAT0 58% Discharging · ~3h 14m left".into(), watts: Some(7.2) },
            BatteryReading { description: "BAT1 32% Charging".into(), watts: Some(24.0) },
        ] };
        let battery = columns.battery_rows(Some(&packs), &regular, &bold);
        let count = battery.len() + 5; // CPU, GPU, RAM, Zram and Swap.
        let normal = crate::settings_list::Viewport::new(346, 578 - 8, 24);
        let short = crate::settings_list::Viewport::new(346, 440 - 8, 24);
        assert!(short.rows < count && count <= normal.rows);

        let rail = power_rail_x(width);
        assert_eq!(power_rail_target(width, normal, count, rail, normal.top), None);
        let last_y = short.top + short.rows as i32 * short.step - 1;
        assert_eq!(power_rail_target(width, short, count, rail, last_y), Some(count - short.rows));
        assert_eq!(power_rail_target(width, short, count, width - 1, short.top), Some(0));
        assert_eq!(power_rail_target(width, short, count, rail, last_y + 1), None);
        assert_eq!(power_rail_target(width, short, count, columns.right, short.top), None);
        assert_eq!(power_rail_target(width, short, count, columns.right + 1, short.top), Some(0));
        for row in [&battery[0], &PowerRow::new("CPU", "", Some(ClockRate::Observed(2499)), "100%")] {
            let c = render(row, width as u16, 2);
            let readout = ink(&c, (columns.clock_right + POWER_COLUMN_GAP) * 2, width * 2);
            assert!(!readout.is_empty());
            assert!(readout.iter().all(|(x, _)| power_rail_target(width, short, count, x / 2, short.top).is_none()));
        }
    }

    #[test]
    fn each_pack_keeps_its_watts_on_its_first_wrapped_line() {
        let regular = Font::try_from_bytes(FONT_REGULAR).unwrap();
        let bold = Font::try_from_bytes(FONT_BOLD).unwrap();
        let columns = PowerColumns::new(320, &bold);
        let battery = BatteryStatus { readings: vec![
            BatteryReading { description: "Plugged in · BAT0 55% Discharging · ~2h 00m left".into(), watts: Some(7.2) },
            BatteryReading { description: "BAT1 80% Charging".into(), watts: Some(12.4) },
        ] };
        let rows = columns.battery_rows(Some(&battery), &regular, &bold);
        assert!(rows.len() > 2);
        assert_eq!((&*rows[0].status, rows[0].label), ("7.2 W", "Battery"));
        let second = rows.iter().find(|row| row.detail.starts_with("BAT1")).unwrap();
        assert_eq!(second.status, "12.4 W");
        assert_eq!(rows.iter().filter(|row| !row.status.is_empty()).count(), 2);
        assert_eq!(columns.battery_rows(None, &regular, &bold)[0].status, "");
    }
}

#[cfg(test)]
mod display_selector_tests {
    use super::*;

    #[test]
    fn every_dropdown_row_is_reachable_at_regular_and_narrow_sizes() {
        for (w, h) in [(600, 578), (420, 440), (320, 400)] {
            let layout = DisplayLayout::new(w);
            assert!(layout.dd_x + layout.dd_w < w);
            assert!(layout.bright_y < DisplaySelector::Resolution.y());
            for (kind, total) in [(DisplaySelector::Resolution, 15), (DisplaySelector::Scale, 3), (DisplaySelector::Rotation, 5)] {
                for cursor in 0..total {
                    let menu = layout.menu(kind, total, cursor, h);
                    assert!(menu.y >= 0 && menu.y + menu.height() <= h);
                    assert!((menu.first..menu.first + menu.count).contains(&cursor));
                    let row = cursor - menu.first;
                    assert_eq!(menu.hit(menu.row_y(row) + DISPLAY_LIST_ROW_H / 2), Some(row));
                    assert_eq!(menu.hit(menu.y - 1), None);
                }
            }
        }
    }
}
