//! Settings lists use the exact rows last painted for pointer and keyboard input.
use crate::*;
use std::sync::Arc;

#[derive(Clone)]
pub(crate) enum RowAction {
    Details,
    Reveal(i32),
    App(DefaultAppKind),
    Wifi,
}

pub(crate) struct Entry {
    tab: SettingsTab,
    pub(crate) section: &'static str,
    id: String,
    pub(crate) title: String,
    pub(crate) subtitle: String,
    pub(crate) extra: String,
    pub(crate) right: String,
    notes: Vec<String>,
    searchable: String,
    action: RowAction,
}

pub(crate) type Entries = Vec<Arc<Entry>>;

/// Marks freshly made entries with the tab they are on.
pub(crate) fn tagged(mut rows: Entries, tab: SettingsTab) -> Entries {
    for row in rows.iter_mut().filter_map(Arc::get_mut) { row.tab = tab; }
    rows
}

impl Entry {
    pub(crate) fn new(section: &'static str, id: impl Into<String>, title: impl Into<String>, subtitle: impl Into<String>,
        right: String, notes: Vec<String>, action: RowAction) -> Arc<Self> {
        let title = title.into();
        let subtitle = subtitle.into();
        let searchable = [section, &title, &subtitle, &right, &notes.join(" ")].join(" ").to_lowercase();
        Arc::new(Self { tab: SettingsTab::Startup, section, id: id.into(), title, subtitle, extra: String::new(), right, notes, searchable, action })
    }

    pub(crate) fn about_row(
        section: &'static str,
        id: impl Into<String>,
        title: impl Into<String>,
        subtitle: impl Into<String>,
        extra: impl Into<String>,
        right: impl Into<String>,
        notes: Vec<String>,
    ) -> Arc<Self> {
        let title = title.into();
        let subtitle = subtitle.into();
        let extra = extra.into();
        let right = right.into();
        let searchable = [section, &title, &subtitle, &extra, &right, &notes.join(" ")].join(" ").to_lowercase();
        Arc::new(Self {
            tab: SettingsTab::About,
            section,
            id: id.into(),
            title,
            subtitle,
            extra,
            right,
            notes,
            searchable,
            action: RowAction::Details,
        })
    }

    fn same_item(&self, other: &Self) -> bool {
        self.tab == other.tab && self.section == other.section && self.id == other.id
            && std::mem::discriminant(&self.action) == std::mem::discriminant(&other.action)
    }
}

pub(crate) fn inventory_entries(data: startup_inventory::Inventory) -> Entries {
    let mut rows = Vec::new();
    let no_ports = data.listener_error.as_deref().unwrap_or("No attributed network listener");
    for (name, scope) in [(USER_SERVICES, data.user), (SYSTEM_SERVICES, data.system)] {
        let empty = scope.units.is_empty() && scope.errors.is_empty();
        let mut units: Vec<_> = scope.units.into_iter().collect();
        // BTreeMap iteration provides the name order within each group.
        units.sort_by_key(|(_, unit)| unit.listeners.is_empty());
        for (title, unit) in units {
            let status = unit.status();
            let ports: std::collections::BTreeSet<_> = unit.listeners.iter().filter_map(|endpoint| {
                let mut fields = endpoint.split_whitespace();
                let protocol = fields.next()?;
                let port = fields.next()?.rsplit(':').next()?.parse::<u16>().ok()?;
                Some(format!("{protocol} {port}"))
            }).collect();
            let right = if ports.is_empty() { "—".to_owned() } else { ports.into_iter().collect::<Vec<_>>().join(" · ") };
            let mut notes = vec![unit.description];
            if unit.listeners.is_empty() { notes.push(no_ports.to_owned()); }
            notes.extend(unit.listeners);
            rows.push(Entry::new(name, title.clone(), title, status, right, notes, RowAction::Details));
        }
        for (probe, error) in scope.errors { rows.push(Entry::new(name, probe, error, "Inventory status", String::new(), vec![], RowAction::Details)); }
        if empty { rows.push(Entry::new(name, "empty", "No services reported", "", String::new(), vec![], RowAction::Details)); }
    }
    if let Some(error) = data.listener_error {
        rows.push(Entry::new("Listening endpoints", "listener-probe", error, "", String::new(), vec![], RowAction::Details));
    }
    for endpoint in data.other_listeners {
        rows.push(Entry::new("Other listening endpoints", endpoint.clone(), "Unattributed listener", "No visible service owner",
            endpoint.clone(), vec![endpoint], RowAction::Details));
    }
    for (desktop_id, app) in data.apps {
        rows.push(Entry::new("Desktop autostart apps", desktop_id, app, "Desktop entry", String::new(), vec![], RowAction::Details));
    }
    rows
}

const USER_SERVICES: &str = "Current user services";
const SYSTEM_SERVICES: &str = "System services";

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum StartupScope {
    #[default]
    User,
    System,
    Other,
}

impl StartupScope {
    const CHOICES: [(Self, &'static str); 3] = [(Self::User, "User"), (Self::System, "System"), (Self::Other, "Other")];

    fn includes(self, section: &str) -> bool {
        match self {
            Self::User => section == USER_SERVICES,
            Self::System => section == SYSTEM_SERVICES,
            Self::Other => !matches!(section, USER_SERVICES | SYSTEM_SERVICES),
        }
    }
}

enum Line {
    Heading(SettingsTab, &'static str, usize),
    Item(Arc<Entry>),
}

#[cfg(test)]
fn project(items: &[Arc<Entry>], query: &str) -> Vec<Line> {
    scoped_rows(items, query, None)
}

fn scoped_rows(items: &[Arc<Entry>], query: &str, scope: Option<StartupScope>) -> Vec<Line> {
    let needle = query.trim().to_lowercase();
    let mut lines = Vec::new();
    let mut last = None;
    let mut heading = 0;
    for item in items.iter().filter(|item| scope.is_none_or(|s| s.includes(item.section)) && (needle.is_empty() || item.searchable.contains(&needle))) {
        if last != Some((item.tab, item.section)) {
            last = Some((item.tab, item.section));
            heading = lines.len();
            lines.push(Line::Heading(item.tab, item.section, 0));
        }
        if let Line::Heading(_, _, count) = &mut lines[heading] { *count += 1; }
        lines.push(Line::Item(item.clone()));
    }
    lines
}

#[derive(Default)]
pub(crate) struct ListState {
    pub(crate) search_open: bool,
    pub(crate) query: String,
    filter_changed: bool,
    lines: Vec<Line>,
    offset: usize,
    cursor: Option<usize>,
    detail: Option<Arc<Entry>>,
    detail_lines: Vec<String>,
    detail_offset: usize,
    pub(crate) reveal_y: Option<i32>,
}

impl ListState {
    /// Something was typed: results replace the page, which otherwise stays as it is.
    pub(crate) fn searching(&self) -> bool { self.search_open && !self.query.trim().is_empty() }

    pub(crate) fn refresh_startup_detail(&mut self, entries: &[Arc<Entry>]) {
        if self.detail.as_ref().is_some_and(|open| open.tab == SettingsTab::Startup) { self.refresh_detail(entries); }
    }

    fn refresh_detail(&mut self, entries: &[Arc<Entry>]) {
        let Some(open) = &self.detail else { return; };
        self.detail = entries.iter().find(|entry| entry.same_item(open)).cloned();
        self.detail_lines.clear();
        if self.detail.is_none() { self.detail_offset = 0; }
    }

    fn replace_lines(&mut self, lines: Vec<Line>, view: Viewport) {
        let previous = self.cursor;
        let selected = previous.and_then(|index| self.lines.get(index));
        self.cursor = match selected {
            Some(Line::Item(old)) => lines.iter().position(|line| {
                matches!(line, Line::Item(item) if item.same_item(old))
            }),
            _ => None,
        };
        let keep_visible = self.filter_changed || previous.is_some_and(|old| {
            (self.offset..self.offset + view.rows).contains(&old)
        });
        if self.filter_changed {
            self.offset = 0;
            self.filter_changed = false;
        }
        if let Some(new) = self.cursor.filter(|_| keep_visible) {
            self.offset = self.offset.min(new).max((new + 1).saturating_sub(view.rows.max(1)));
        }
        self.offset = self.offset.min(view.max_offset(lines.len()));
        self.lines = lines;
    }

    fn navigate(&mut self, keysym: u32, view: Viewport) {
        let n = self.lines.len();
        let page = view.rows.max(1);
        let anchor = self.cursor.unwrap_or(self.offset);
        let target = match keysym {
            0xff50 => 0, 0xff57 => n.saturating_sub(1),
            0xff52 => anchor.saturating_sub(1), 0xff54 => if self.cursor.is_some() {anchor + 1} else {anchor},
            0xff55 => anchor.saturating_sub(page), _ => anchor.saturating_add(page),
        }.min(n.saturating_sub(1));
        let down = matches!(keysym, 0xff50 | 0xff54 | 0xff56);
        let before = (0..=target).rev().find(|i| matches!(self.lines.get(*i), Some(Line::Item(_))));
        let after = (target..n).find(|i| matches!(self.lines.get(*i), Some(Line::Item(_))));
        self.cursor = if down { after.or(before) } else { before.or(after) };
        if let Some(pos) = self.cursor {
            self.offset = self.offset.min(pos).max((pos + 1).saturating_sub(page)).min(view.max_offset(n));
            if keysym == 0xff50 { self.offset = 0; }
        }
    }

    // Pointer input supplies a painted row. Enter uses the current selection or the first result.
    fn activate(&mut self, clicked: Option<usize>) -> Option<Arc<Entry>> {
        let index = clicked.or(self.cursor).or_else(|| {
            self.lines.iter().position(|line| matches!(line, Line::Item(_)))
        })?;
        let Line::Item(item) = self.lines.get(index)? else { return None; };
        self.cursor = Some(index);
        Some(item.clone())
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Viewport {
    pub(crate) top: i32,
    pub(crate) step: i32,
    pub(crate) rows: usize,
}

impl Viewport {
    pub(crate) fn new(top: i32, bottom: i32, step: i32) -> Self {
        Self { top, step, rows: (bottom.saturating_sub(top).max(0) / step) as usize }
    }

    pub(crate) fn max_offset(self, count: usize) -> usize { count.saturating_sub(self.rows.max(1)) }

    pub(crate) fn hit(self, offset: usize, count: usize, y: i32) -> Option<usize> {
        if y < self.top { return None; }
        let slot = ((y - self.top) / self.step) as usize;
        let index = offset.min(self.max_offset(count)) + slot;
        (slot < self.rows && index < count).then_some(index)
    }

    pub(crate) fn rail(self, c: &mut Canvas, x: i32, offset: usize, count: usize) {
        if self.rows == 0 || count <= self.rows { return; }
        let track = self.rows as i32 * self.step;
        let handle = (track as f32 * self.rows as f32 / count as f32).round() as i32;
        let handle = handle.clamp(10.min(track), track);
        let pos = offset.min(self.max_offset(count)) * (track - handle) as usize / self.max_offset(count);
        c.draw_round_rect(x, self.top, 4, track, 2, Color::rgb(216, 229, 232));
        c.draw_round_rect(x, self.top + pos as i32, 4, handle, 2, Color::rgb(111, 166, 164));
    }

    pub(crate) fn rail_offset(self, count: usize, y: i32) -> usize {
        let track = (self.rows as i32 * self.step - 1).max(1);
        (y - self.top).clamp(0, track) as usize * self.max_offset(count) / track as usize
    }
}

pub(crate) fn fit(font: &Font<'static>, text: &str, size: f32, width: i32) -> String {
    if width <= 4 { return String::new(); }
    if measure_text(font, text, size) <= width { return text.into(); }
    let ends: Vec<_> = text.char_indices().map(|(i, _)| i).collect();
    let room = width - measure_text(font, "…", size);
    let n = ends.partition_point(|i| measure_text(font, &text[..*i], size) <= room);
    format!("{}…", &text[..ends[n.saturating_sub(1)]])
}

pub(crate) fn wrapped(font: &Font<'static>, text: &str, width: i32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for c in text.chars() {
        line.push(c);
        if measure_text(font, &line, 13.0) > width && line.len() > c.len_utf8() {
            line.pop();
            let tail = match line.rfind(char::is_whitespace) {
                Some(space) => line.split_off(space).trim_start().to_string(), None => String::new(),
            };
            lines.push(std::mem::replace(&mut line, tail));
            line.push(c);
        }
    }
    if !line.is_empty() { lines.push(line); }
    lines
}

impl Aurora {
    pub(crate) fn browse_list(&self) -> bool {
        matches!(self.settings.tab, SettingsTab::Startup | SettingsTab::About) || self.settings.list.searching() || self.settings.list.detail.is_some()
    }

    pub(crate) fn list_view(&self) -> Viewport {
        let h = i32::from(self.settings_geometry().3);
        let detail = self.settings.list.detail.is_some();
        let top = if detail {
            96
        } else if self.settings.tab == SettingsTab::Startup
            || (self.settings.tab == SettingsTab::About && !self.settings.list.searching())
        {
            108
        } else {
            87
        };
        Viewport::new(top, h - 30, if detail { 24 } else { 39 })
    }

    pub(crate) fn draw_settings_list(&mut self, c: &mut Canvas) {
        let state = &self.settings.list;
        let sx = SIDEBAR_WIDTH + 24;
        let right = i32::from(c.width) - 24;
        let width = right - sx;
        let view = self.list_view();
        let title = state.detail.as_ref().map_or(self.settings.tab, |item| item.tab).title();
        c.draw_text(&self.bold, title, sx, 22, 24.0, INK);
        if let Some(item) = state.detail.clone() {
            c.draw_text(&self.bold, "‹  Back", sx, 59, 14.0, MINT_DARK);
            c.draw_text(&self.regular, item.section, sx + 71, 60, 12.0, MUTED);
            let mut parts = vec![item.title.as_str(), item.subtitle.as_str()];
            if !item.extra.is_empty() && item.notes.is_empty() { parts.push(&item.extra); }
            if !item.right.is_empty() && item.notes.is_empty() { parts.push(&item.right); }
            parts.extend(item.notes.iter().map(String::as_str));
            let lines: Vec<_> = parts.into_iter().filter(|s| !s.is_empty())
                .flat_map(|s| wrapped(&self.regular, s, width - 38)).collect();
            let offset = state.detail_offset.min(view.max_offset(lines.len()));
            draw_card(c, sx, view.top - 8, width, view.rows as i32 * view.step + 14);
            for (slot, text) in lines.iter().skip(offset).take(view.rows).enumerate() {
                c.draw_text(&self.regular, text, sx + 14, view.top + slot as i32 * view.step, 13.0, INK);
            }
            view.rail(c, right - 7, offset, lines.len());
            self.settings.list.detail_lines = lines;
            self.settings.list.detail_offset = offset;
            return;
        }

        let startup = self.settings.tab == SettingsTab::Startup;
        let about_view = self.settings.tab == SettingsTab::About && !state.searching();
        let loading = startup && self.settings_cache.startup.is_none();
        let here = self.tab_entries(self.settings.tab);
        let mut lines = scoped_rows(&here, &state.query, startup.then_some(self.settings.startup_scope));
        if state.searching() {
            for tab in SettingsTab::ALL.into_iter().filter(|&tab| tab != self.settings.tab) {
                lines.extend(scoped_rows(&self.tab_entries(tab), &state.query, None));
            }
        }
        self.settings.list.replace_lines(lines, view);
        let state = &self.settings.list;
        let lines = &state.lines;
        let offset = state.offset;
        let cursor = state.cursor;
        let count = lines.iter().filter(|line| matches!(line, Line::Item(_))).count();
        if startup {
            let y = view.top - 50;
            let button_w = (width / 3).min(82);
            for (i, (scope, label)) in StartupScope::CHOICES.iter().enumerate() {
                let x = sx + i as i32 * button_w;
                let selected = *scope == self.settings.startup_scope;
                c.draw_round_rect(x, y, button_w - 4, 38, 8, if selected { MINT_DARK } else { Color::rgb(220, 235, 237) });
                c.draw_text_center(&self.bold, label, x + (button_w - 4) / 2, y + 11, 13.0,
                    if selected { Color::rgb(255, 255, 255) } else { INK });
            }
        } else if about_view {
            let (bx, by, bw, bh) = self.about_update_button_rect();
            let busy = matches!(
                self.update_state,
                crate::update::UpdateState::Checking | crate::update::UpdateState::Updating(_)
            );
            let fill = if busy { Color::rgb(168, 204, 202) } else { MINT_DARK };
            c.draw_round_rect(bx, by, bw, bh, 9, fill);
            c.draw_text_center(&self.bold, self.about_update_button_label(), bx + bw / 2, by + 9, 13.0, Color::rgb(255, 255, 255));
            let (status, status_color) = self.about_update_status();
            let status_x = bx + bw + 12;
            let status_w = (right - status_x).max(20);
            c.draw_text(&self.regular, &fit(&self.regular, &status, 12.0, status_w), status_x, by + 10, 12.0, status_color);
        }
        draw_card(c, sx, view.top - 6, width, (view.rows as i32 * view.step + 12).max(35));
        if lines.is_empty() {
            let hint = if loading { "Reading services and listening endpoints…" }
                else if state.query.is_empty() { "No items in this tab" } else { "Nothing found in Settings" };
            c.draw_text(&self.regular, hint, sx + 14, view.top + 14, 13.0, MUTED);
        }
        for (slot, line) in lines.iter().skip(offset).take(view.rows).enumerate() {
            let y = view.top + slot as i32 * view.step;
            match line {
                Line::Heading(tab, section, n) => {
                    let name = if *tab == self.settings.tab { (*section).to_owned() } else { format!("{} › {section}", tab.title()) };
                    c.draw_round_rect(sx + 6, y + 3, width - 20, 30, 6, Color::rgb(227, 239, 241));
                    c.draw_text(&self.bold, &fit(&self.bold, &name, 13.0, width - 80), sx + 14, y + 10, 13.0, MINT_DARK);
                    c.draw_text_right(&self.regular, &n.to_string(), right - 23, y + 11, 12.0, MUTED);
                }
                Line::Item(item) => {
                    if cursor == Some(offset + slot) {
                        c.draw_round_rect(sx + 6, y, width - 20, view.step - 1, 5, Color::rgb(200, 234, 225));
                    }
                    if about_view {
                        let label_w = if width < 360 { 76 } else { 88 };
                        let right_edge = right - 21;
                        let mid_right = if !item.right.is_empty() {
                            let max_right_w = (width * 36 / 100).max(54);
                            let shown = fit(&self.bold, &item.right, 12.0, max_right_w);
                            let right_w = measure_text(&self.bold, &shown, 12.0);
                            c.draw_text_right(&self.bold, &shown, right_edge, y + 11, 12.0, MINT_DARK);
                            right_edge - right_w - 12
                        } else {
                            right_edge
                        };
                        c.draw_text(&self.bold, &fit(&self.bold, &item.title, 12.5, label_w), sx + 14, y + 11, 12.5, INK);
                        let mid_x = sx + 14 + label_w + 8;
                        let mid_w = (mid_right - mid_x).max(20);
                        if !item.extra.is_empty() {
                            c.draw_text(&self.regular, &fit(&self.regular, &item.subtitle, 12.0, mid_w), mid_x, y + 4, 12.0, INK);
                            c.draw_text(&self.regular, &fit(&self.regular, &item.extra, 11.0, mid_w), mid_x, y + 21, 11.0, MUTED);
                        } else {
                            c.draw_text(&self.regular, &fit(&self.regular, &item.subtitle, 12.0, mid_w), mid_x, y + 11, 12.0, SOFT_INK);
                        }
                    } else {
                        let has_right = !item.right.is_empty();
                        let left_w = if has_right { (width * 54 / 100 - 18).max(30) } else { width - 42 };
                        let left = fit(&self.bold, &item.title, 13.0, left_w);
                        c.draw_text(&self.bold, &left, sx + 14, y + 4, 13.0, INK);
                        let sub = if item.extra.is_empty() {
                            item.subtitle.clone()
                        } else {
                            format!("{} {}", item.subtitle, item.extra)
                        };
                        c.draw_text(&self.regular, &fit(&self.regular, &sub, 11.0, left_w), sx + 14, y + 22, 11.0, MUTED);
                        if has_right {
                            let shown = fit(&self.regular, &item.right, 11.5, width - left_w - 55);
                            c.draw_text_right(&self.regular, &shown, right - 21, y + 11, 11.5, MINT_DARK);
                        }
                    }
                }
            }
        }
        view.rail(c, right - 7, offset, lines.len());
        if !lines.is_empty() {
            let footer = format!("{count} item{}  ·  {}–{} of {} rows", if count == 1 { "" } else { "s" }, offset + 1, (offset + view.rows).min(lines.len()), lines.len());
            c.draw_text(&self.regular, &footer, sx + 5, i32::from(c.height) - 22, 10.5, MUTED);
        }
    }

    pub(crate) fn draw_settings_search_button(&self, c: &mut Canvas) {
        let right = i32::from(c.width) - 24;
        let state = &self.settings.list;
        c.draw_round_rect(right - 81, 18, 81, 31, 9, if state.search_open { MINT_DARK } else { Color::rgb(218, 235, 237) });
        let color = if state.search_open { Color::rgb(255,255,255) } else { MINT_DARK };
        c.draw_text_center(&self.bold, "Search", right - 40, 26, 13.0, color);
        let sx = SIDEBAR_WIDTH + 24;
        let end = right - 89;
        if !state.search_open {
            c.draw_text_right(&self.regular, &format_date(), end - 2, 27, 13.0, SOFT_INK);
        } else if state.detail.is_none() {
            // In the header row, so that the page below keeps its place.
            let w = end - sx;
            c.draw_round_rect(sx, 18, w, 31, 10, Color::rgb(101, 167, 161));
            c.draw_round_rect(sx + 1, 19, w - 2, 29, 9, Color::rgb(255, 255, 255));
            let shown = if state.query.is_empty() { "Search all settings" } else { &state.query };
            let mut start = 0;
            while start < shown.len() && measure_text(&self.regular, &shown[start..], 14.0) > w - 46 {
                start += shown[start..].chars().next().unwrap().len_utf8();
            }
            let shown = &shown[start..];
            c.draw_text(&self.regular, shown, sx + 12, 26, 14.0, if state.query.is_empty() { MUTED } else { INK });
            let caret = if state.query.is_empty() { 0 } else { measure_text(&self.regular, shown, 14.0) };
            c.draw_rect(sx + 12 + caret, 23, 1, 21, MINT_DARK);
            if !state.query.is_empty() { c.draw_text_center(&self.bold, "×", end - 18, 22, 20.0, MUTED); }
        }
    }
}

impl SettingsTab {
    /// In the order of the icons on the left.
    pub(crate) const ALL: [Self; 11] = [
        Self::Display, Self::Power, Self::Wallpaper, Self::Audio, Self::Network, Self::Bluetooth,
        Self::Startup, Self::Apps, Self::Shortcuts, Self::Multitask, Self::About,
    ];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Display => "Display", Self::Power => "Power", Self::Wallpaper => "Wallpaper",
            Self::Audio => "Audio", Self::Network => "Network", Self::Bluetooth => "Bluetooth",
            Self::Startup => "Startup", Self::Apps => "Apps", Self::Shortcuts => "Keyboard",
            Self::Multitask => "Multitask", Self::About => "About",
        }
    }
}

impl Aurora {
    fn focus_settings_list(&self) -> AnyResult<()> {
        self.conn.set_input_focus(InputFocus::POINTER_ROOT, self.ui.settings, CURRENT_TIME)?;
        Ok(())
    }

    fn toggle_tab_search(&mut self) -> AnyResult<()> {
        let open = !self.settings.list.search_open || self.settings.list.detail.is_some();
        self.settings.list = ListState { search_open: open, ..ListState::default() };
        if open {
            self.settings.wifi_password_editing = false;
            self.settings.terminal_editing = false;
            self.settings.auto_power_saver_editing = false;
            self.settings.auto_power_saver_slider_dragging = false;
            self.settings.display_dropdown_open = false;
            self.settings.shortcut_capture = None;
            // Results come from every tab: have their values ready.
            for tab in SettingsTab::ALL { self.request_settings_data(tab); }
            self.ensure_wifi_refresh_started(false);
        }
        self.focus_settings_list()?;
        self.redraw_settings()
    }

    pub(crate) fn select_network_row(&mut self, ssid: &str) -> AnyResult<()> {
        let Some(index) = self.settings.wifi_networks.iter().position(|n| n.ssid == ssid)
            else { return self.redraw_settings(); };
        if self.settings.wifi_selected.as_deref() != Some(ssid) { self.settings.wifi_password.clear(); }
        self.settings.wifi_selected = Some(ssid.to_owned());
        self.settings.wifi_password_editing = true;
        self.settings.wifi_disconnect_confirm = false;
        self.settings.wifi_status = Some(format!("Selected {ssid}"));
        let view = self.wifi_layout().list;
        let n = self.settings.wifi_networks.len();
        self.settings.wifi_scroll = self.settings.wifi_scroll.min(index).max(index.saturating_add(1).saturating_sub(view.rows)).min(view.max_offset(n));
        self.focus_settings_list()?;
        self.redraw_settings()
    }

    fn open_settings_row(&mut self, clicked: Option<usize>) -> AnyResult<()> {
        let Some(entry) = self.settings.list.activate(clicked) else { return Ok(()); };
        if entry.tab != self.settings.tab && !matches!(entry.action, RowAction::Details) {
            self.show_settings_tab(entry.tab)?;
        }
        match &entry.action {
            RowAction::Details => {
                self.settings.list.detail = Some(entry);
                self.settings.list.detail_offset = 0;
            }
            RowAction::Wifi => {
                self.settings.list = ListState::default();
                return self.select_network_row(&entry.id);
            }
            RowAction::App(kind) => {
                let apps = self.available_apps(*kind);
                let Some(row) = apps.iter().position(|app| app.command == entry.id) else { return self.redraw_settings(); };
                let first = row.min(apps.len().saturating_sub(6));
                self.settings.app_kind = *kind;
                self.settings.scroll = first as i32 * 29;
                self.settings.list = ListState { reveal_y: Some(181 + (row - first) as i32 * 29), ..ListState::default() };
            }
            RowAction::Reveal(y) => {
                let target = if self.settings.tab == SettingsTab::Shortcuts {
                    self.settings.scroll = (*y - crate::input_settings::CONTENT_TOP - 40).clamp(0, self.keyboard_scroll_max());
                    *y - self.settings.scroll
                } else if let Some(row) = WALLPAPERS.iter()
                    .position(|asset| self.settings.tab == SettingsTab::Wallpaper && asset.name == entry.title) {
                    self.settings.scroll = (row as i32).min(self.wallpaper_scroll_max());
                    *y + (row as i32 - self.settings.scroll) * WALLPAPER_ROW_H
                } else { *y };
                self.settings.list = ListState { reveal_y: Some(target), ..ListState::default() };
            },
        }
        self.focus_settings_list()?;
        self.redraw_settings()
    }

    pub(crate) fn settings_list_click(&mut self, x: i32, y: i32) -> AnyResult<bool> {
        let right = i32::from(self.settings_geometry().2) - 24;
        let sx = SIDEBAR_WIDTH + 24;
        if (right - 81..right).contains(&x) && (18..49).contains(&y) {
            self.toggle_tab_search()?;
            return Ok(true);
        }
        if x < SIDEBAR_WIDTH { return Ok(false); }
        if self.settings.list.search_open && self.settings.list.detail.is_none() && (14..53).contains(&y) {
            if (right - 89 - 36..right - 89).contains(&x) {
                self.settings.list.query.clear();
                self.settings.list.filter_changed = true;
                self.redraw_settings()?;
            }
            return self.focus_settings_list().map(|_| true);
        }
        if !self.browse_list() {
            // The page is in use again; keys belong to its own fields.
            self.settings.list.search_open = false;
            self.settings.list.reveal_y = None;
            return Ok(false);
        }
        self.focus_settings_list()?;
        let view = self.list_view();
        if self.settings.list.detail.is_some() {
            if (sx..sx + 69).contains(&x) && (50..86).contains(&y) {
                self.settings.list.detail = None;
                self.redraw_settings()?;
            } else if (right - 17..right).contains(&x) && (view.top..view.top + view.step * view.rows as i32).contains(&y) {
                self.settings.list.detail_offset = view.rail_offset(self.settings.list.detail_lines.len(), y);
                self.redraw_settings()?;
            }
            return Ok(true);
        }
        if self.settings.tab == SettingsTab::Startup && (view.top - 50..view.top - 12).contains(&y) {
            let w = ((right - sx) / 3).min(82).max(1);
            if (sx..sx + w * 3).contains(&x) {
                self.settings.startup_scope = StartupScope::CHOICES[((x - sx) / w) as usize].0;
                self.settings.list.cursor = None;
                self.settings.list.filter_changed = true;
                self.redraw_settings()?;
            }
            return Ok(true);
        }
        if self.settings.tab == SettingsTab::About && !self.settings.list.searching() {
            let (bx, by, bw, bh) = self.about_update_button_rect();
            if (bx..bx + bw).contains(&x) && (by..by + bh).contains(&y) {
                self.trigger_about_update_button()?;
                return Ok(true);
            }
        }
        let n = self.settings.list.lines.len();
        if (right - 17..right).contains(&x) && (view.top..view.top + view.rows as i32 * view.step).contains(&y) {
            self.settings.list.offset = view.rail_offset(n, y);
            self.settings.list.cursor = None;
            self.redraw_settings()?;
        } else if (sx..right - 12).contains(&x) {
            if let Some(index) = view.hit(self.settings.list.offset, n, y) { self.open_settings_row(Some(index))?; }
        }
        Ok(true)
    }

    pub(crate) fn scroll_settings_list(&mut self, steps: i32) -> AnyResult<()> {
        let view = self.list_view();
        let state = &mut self.settings.list;
        let (offset, count) = if state.detail.is_some() { (&mut state.detail_offset, state.detail_lines.len()) }
            else { (&mut state.offset, state.lines.len()) };
        let old = *offset;
        *offset = offset.saturating_add_signed(steps as isize).min(view.max_offset(count));
        if *offset != old { self.redraw_settings()?; }
        Ok(())
    }

    pub(crate) fn settings_list_key(&mut self, keysym: u32, ctrl: bool, alt: bool, command: bool) -> AnyResult<bool> {
        if !ctrl && !alt && !command && self.display_selector_key(keysym)? { return Ok(true); }
        if !self.browse_list() {
            if !self.settings.list.search_open { return Ok(false); }
            // Nothing typed yet, so there is no list to move in.
            if matches!(keysym, 0xff0d | 0xff50..=0xff57) { return Ok(true); }
        }
        let view = self.list_view();
        let state = &mut self.settings.list;
        if state.detail.is_some() {
            let last = view.max_offset(state.detail_lines.len());
            state.detail_offset = match keysym {
                0xff1b | 0xff08 | 0xff0d => { state.detail = None; 0 }
                0xff50 => 0, 0xff57 => last,
                0xff52 => state.detail_offset.saturating_sub(1),
                0xff54 => (state.detail_offset + 1).min(last),
                0xff55 => state.detail_offset.saturating_sub(view.rows),
                0xff56 => (state.detail_offset + view.rows).min(last),
                _ => return Ok(state.search_open),
            };
        } else if self.settings.tab == SettingsTab::Startup && ctrl && matches!(keysym, 0xff51 | 0xff53) {
            let index = StartupScope::CHOICES.iter().position(|(s, _)| *s == self.settings.startup_scope).unwrap_or(0);
            self.settings.startup_scope = StartupScope::CHOICES[(index + if keysym == 0xff51 { 2 } else { 1 }) % 3].0;
            state.cursor = None;
            state.filter_changed = true;
        } else if matches!(keysym, 0xff50 | 0xff57 | 0xff52 | 0xff54 | 0xff55 | 0xff56) {
            state.navigate(keysym, view);
        } else if keysym == 0xff0d {
            self.open_settings_row(None)?;
            return Ok(true);
        } else if state.search_open {
            match keysym {
                0xff1b => { self.settings.list = ListState::default(); self.redraw_settings()?; return Ok(true); }
                0xff08 => { state.query.pop(); }
                0x75 | 0x55 if ctrl => state.query.clear(),
                _ if !ctrl && !alt && !command && state.query.chars().count() < 128 => {
                    let v = if keysym >= 0x01000000 { keysym - 0x01000000 } else if keysym <= 0xff { keysym } else { 0 };
                    if let Some(c) = char::from_u32(v).filter(|c| !c.is_control()) { state.query.push(c); } else { return Ok(true); }
                }
                _ => return Ok(true),
            }
            state.filter_changed = true;
        } else { return Ok(false); }
        self.redraw_settings()?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn startup_scopes_services_and_sorts_and_searches_all_ports() {
        let mut data = startup_inventory::Inventory::default();
        for scope in [&mut data.user, &mut data.system] {
            scope.units.entry("aaa.service".into()).or_default();
            let svc = scope.units.entry("zzz.service".into()).or_default();
            svc.listeners.extend(["TCP [::]:4123".into(), "UDP 127.0.0.1:5123".into()]);
        }
        let entries = inventory_entries(data);
        for scope in [StartupScope::User, StartupScope::System] {
            let rows = scoped_rows(&entries, "", Some(scope));
            assert_eq!(rows.len(), 3);
            assert!(matches!(&rows[1], Line::Item(row) if row.id == "zzz.service" && row.right == "TCP 4123 · UDP 5123"));
            assert_eq!(scoped_rows(&entries, "udp", Some(scope)).len(), 2);
            let hits = scoped_rows(&entries, "udp 5123", Some(scope));
            assert!(matches!(&hits[1], Line::Item(row) if scope.includes(row.section) && row.id == "zzz.service"));
        }
    }

    #[test]
    fn filtered_hit_at_the_bottom_resolves_the_exact_identity() {
        let items: Entries = (0..47).map(|n| {
            let id = format!("{}-{n}", if n % 2 == 0 { "LAB" } else { "Elsewhere" });
            Entry::new("Wi-Fi", id.clone(), id, "", String::new(), vec![], RowAction::Wifi)
        }).collect();
        let lines = project(&items, "lAb");
        let viewport = Viewport::new(115, 240, 39);
        assert_eq!(lines.len(), 25);
        let offset = viewport.max_offset(lines.len());
        let hit = viewport.hit(offset, lines.len(), 115 + 2 * 39 + 38).unwrap();
        assert!(matches!(&lines[hit], Line::Item(row) if matches!(row.action, RowAction::Wifi) && row.id == "LAB-46"));
        assert!(viewport.hit(offset, lines.len(), 115 + 3 * 39).is_none());
        assert!(project(&items, "no such SSID").is_empty());
    }
    #[test]
    fn enter_opens_the_third_endpoint_after_redraw_and_inventory_refresh() {
        fn endpoints(addresses: &[&str]) -> Entries {
            inventory_entries(startup_inventory::Inventory {
                other_listeners: addresses.iter().map(|address| (*address).to_owned()).collect(),
                ..Default::default()
            })
        }
        let view = Viewport::new(0, 78, 39);
        let tcp = "TCP 127.0.0.1:48131";
        let tcp2 = "TCP 127.0.0.1:48132";
        let udp = "UDP [::]:48133";
        let first = endpoints(&[tcp, tcp2, udp]);
        let mut state = ListState::default();
        state.replace_lines(project(&first, "Unattributed"), view);
        for key in [0xff50, 0xff54, 0xff54] {
            state.navigate(key, view);
            state.replace_lines(project(&first, "Unattributed"), view);
        }
        assert_eq!(state.activate(None).unwrap().right, udp);

        let refreshed = endpoints(&[tcp2, udp, tcp]);
        state.replace_lines(project(&refreshed, "4813"), view);
        let detail = state.activate(None).unwrap();
        assert_eq!(detail.right, udp);
        assert_eq!(detail.notes, [udp]);
    }

    #[test]
    fn service_selection_survives_status_changes_and_stays_in_its_scope() {
        fn snapshot(system_status: &str) -> Entries {
            let mut data = startup_inventory::Inventory::default();
            for (scope, status) in [(&mut data.user, "active/running"), (&mut data.system, system_status)] {
                scope.units.entry("qa-same.service".into()).or_default().runtime = status.into();
            }
            inventory_entries(data)
        }
        let view = Viewport::new(0, 156, 39);
        let mut state = ListState::default();
        state.replace_lines(project(&snapshot("active/running"), "qa-same"), view);
        state.navigate(0xff57, view);
        state.replace_lines(project(&snapshot("failed/failed"), "qa-same"), view);
        let detail = state.activate(None).unwrap();
        assert_eq!(detail.section, "System services");
        assert_eq!(detail.id, "qa-same.service");
        assert_eq!(detail.subtitle, "failed/failed");
    }

    #[test]
    fn open_startup_detail_follows_unfiltered_service_and_closes_on_removal() {
        fn service(scope: &'static str, state: &str, port: &str) -> Arc<Entry> {
            Entry::new(scope, "foo.service", "foo.service", state, port.into(),
                vec![port.into()], RowAction::Details)
        }
        let user = "Current user services";
        let system = "System services";
        let first = vec![service(user, "active/running", "TCP :4813"), service(system, "active/running", "TCP :4813")];
        let view = Viewport::new(0, 39, 39);
        let mut state = ListState { query: "4813".into(), search_open: true, ..Default::default() };
        state.replace_lines(project(&first, &state.query), view);
        state.navigate(0xff54, view);
        state.detail = state.activate(None);
        state.detail_offset = 2;
        let list_offset = state.offset;

        let fresh = vec![service(system, "active/running", "TCP :4813"), service(user, "failed/failed", "TCP :5914")];
        state.refresh_detail(&fresh);
        let open = state.detail.as_ref().unwrap();
        assert_eq!(open.section, user);
        assert_eq!(open.subtitle, "failed/failed");
        assert_eq!(open.notes, ["TCP :5914"]);
        assert_eq!(state.detail_offset, 2);
        assert_eq!(state.offset, list_offset);

        state.refresh_detail(&fresh[..1]);
        assert!(state.detail.is_none());
        assert!(state.search_open);
        assert_eq!(state.query, "4813");
        state.replace_lines(project(&fresh[..1], &state.query), view);
        assert!(state.cursor.is_none());
        assert_eq!(state.activate(None).unwrap().section, system);
    }

    #[test]
    fn filtered_wifi_activation_preserves_the_exact_ssid() {
        let rows: Entries = ["Cafe", " Cafe "].into_iter().map(|ssid| {
            Entry::new("Wi-Fi networks", ssid, ssid, "", String::new(), vec![], RowAction::Wifi)
        }).collect();
        let view = Viewport::new(0, 156, 39);
        let mut state = ListState::default();
        state.replace_lines(project(&rows, ""), view);
        state.navigate(0xff57, view);
        state.filter_changed = true;
        state.replace_lines(project(&rows, "cafe"), view);
        assert_eq!(state.activate(None).unwrap().id, " Cafe ");
    }

    #[test]
    fn the_same_reading_on_two_tabs_stays_two_results() {
        let cpu = || vec![Entry::new("Computer", "CPU", "CPU", "8 cores", String::new(), vec![], RowAction::Details)];
        let rows = [tagged(cpu(), SettingsTab::Power), tagged(cpu(), SettingsTab::About)].concat();
        let lines = project(&rows, "cpu");
        assert!(matches!(lines[..], [Line::Heading(SettingsTab::Power, _, 1), Line::Item(_), Line::Heading(SettingsTab::About, _, 1), Line::Item(_)]));
        assert!(!rows[0].same_item(&rows[1]));
    }

}
