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
use crate::layout::*;
use crate::draw_helpers::*;
use crate::pixels::*;
use crate::system::*;
use crate::textutil::*;
use crate::procutil::*;

pub(crate) fn app_menu_items() -> [AppMenuItem; 8] {
    [
        AppMenuItem {
            label: "Terminal",
            hint: "Open shell",
            action: AppAction::Terminal,
        },
        AppMenuItem {
            label: "File Manager",
            hint: "Open Aurora Files",
            action: AppAction::Files,
        },
        AppMenuItem {
            label: "Browser",
            hint: "Launch web browser",
            action: AppAction::Browser,
        },
        AppMenuItem {
            label: "Camera",
            hint: "Take photos",
            action: AppAction::Camera,
        },
        AppMenuItem {
            label: "Recorder",
            hint: "Record your screen",
            action: AppAction::Recorder,
        },
        AppMenuItem {
            label: "Settings",
            hint: "Desktop settings",
            action: AppAction::Settings,
        },
        AppMenuItem {
            label: "More",
            hint: "All desktop apps",
            action: AppAction::More,
        },
        AppMenuItem {
            label: "About Aurora",
            hint: "Version and session details",
            action: AppAction::About,
        },
    ]
}

pub(crate) const LAUNCHER_TOP: i32 = 59;

pub(crate) fn launcher_step(height: u16) -> i32 {
    ((i32::from(height) - LAUNCHER_TOP - 8) / app_menu_items().len() as i32).clamp(1, 42)
}

pub(crate) fn launcher_hit(height: u16, y: i32) -> Option<AppAction> {
    let step = launcher_step(height);
    let pos = y.checked_sub(LAUNCHER_TOP)?;
    if pos < 0 || pos % step >= (step - 4).max(1) { return None; }
    app_menu_items().get((pos / step) as usize).map(|item| item.action)
}

fn normalized_search_text(value: &str) -> String {
    value
        .chars()
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn edit_distance(left: &str, right: &str) -> usize {
    let right = right.chars().collect::<Vec<_>>();
    let mut previous = (0..=right.len()).collect::<Vec<_>>();
    for (row, left_ch) in left.chars().enumerate() {
        let mut current = vec![row + 1];
        for (col, right_ch) in right.iter().enumerate() {
            current.push(
                (previous[col + 1] + 1)
                    .min(current[col] + 1)
                    .min(previous[col] + usize::from(left_ch != *right_ch)),
            );
        }
        previous = current;
    }
    previous[right.len()]
}

pub(crate) fn fuzzy_app_score(query: &str, entry: &DesktopEntry) -> Option<usize> {
    let query = normalized_search_text(query);
    if query.is_empty() {
        return Some(0);
    }
    let searchable = format!(
        "{} {} {} {}",
        entry.name, entry.category, entry.categories, entry.keywords
    )
    .to_ascii_lowercase();
    let joined = normalized_search_text(&searchable);
    if let Some(position) = joined.find(&query) {
        return Some(position);
    }

    let mut best = edit_distance(&query, &normalized_search_text(&entry.name));
    for word in searchable.split(|ch: char| !ch.is_alphanumeric()) {
        if !word.is_empty() {
            best = best.min(edit_distance(&query, &normalized_search_text(word)));
        }
    }
    let tolerance = 2usize.max((query.chars().count() + 2) / 3);
    (best <= tolerance).then_some(100 + best)
}

pub(crate) fn app_catalog_rows(
    query: &str,
    expanded_categories: &HashSet<String>,
) -> Vec<AppCatalogRow> {
    let searching = !query.trim().is_empty();
    let snapshot = cached_desktop_entries();
    let mut entries = snapshot.iter()
        .filter_map(|entry| fuzzy_app_score(query, entry).map(|score| (score, entry)))
        .collect::<Vec<_>>();
    // Empty-query rows already have the snapshot's category/name order.
    if searching {
        entries.sort_by(|(score_a, a), (score_b, b)| {
            score_a
                .cmp(score_b)
                .then(category_rank(&a.category).cmp(&category_rank(&b.category)))
                .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
    }

    let mut rows = Vec::new();
    for category in ["Internet", "System", "Program", "Media", "Other"] {
        let category_entries = entries
            .iter()
            .filter(|(_, entry)| entry.category == category)
            .collect::<Vec<_>>();
        if category_entries.is_empty() {
            continue;
        }
        let expanded = searching || expanded_categories.contains(category);
        rows.push(AppCatalogRow::Category {
            name: category.to_string(),
            count: category_entries.len(),
            expanded,
        });
        if expanded {
            rows.extend(category_entries.into_iter().map(|(_, entry)| AppCatalogRow::App {
                name: entry.name.clone(),
                command: entry.command.clone(),
            }));
        }
    }
    rows
}

#[cfg(test)]
mod app_search_tests {
    use super::*;

    fn entry(name: &str) -> DesktopEntry {
        DesktopEntry {
            name: name.to_string(),
            category: "Internet".to_string(),
            command: "true".to_string(),
            categories: "Network;WebBrowser;".to_string(),
            mime_types: String::new(),
            keywords: "web;browser;".to_string(),
        }
    }

    #[test]
    fn fuzzy_search_tolerates_missing_and_wrong_characters() {
        let chrome = entry("Google Chrome");
        assert!(fuzzy_app_score("gogle", &chrome).is_some());
        assert!(fuzzy_app_score("chrom", &chrome).is_some());
        assert!(fuzzy_app_score("zzqq", &chrome).is_none());
    }
}

fn category_rank(category: &str) -> usize {
    match category {
        "Internet" => 0,
        "System" => 1,
        "Program" => 2,
        "Media" => 3,
        _ => 4,
    }
}

pub(crate) fn folder_entries_for(mode: FolderMode, sort: FolderSort) -> Vec<FolderEntry> {
    let home = home_dir();
    let path = folder_path_for(mode);
    let mut entries = folder_entries_in(path, sort);
    if entries.is_empty() && mode == FolderMode::Home {
        for (name, mode) in [
            ("Pictures", FolderMode::Pictures),
            ("Music", FolderMode::Music),
            ("Videos", FolderMode::Videos),
        ] {
            entries.push(FolderEntry {
                name: name.to_string(),
                path: home.join(mode.title()),
                kind: FileKind::Directory,
            });
        }
        sort_folder_entries(&mut entries, sort);
    }
    entries
}

pub(crate) fn folder_path_for(mode: FolderMode) -> PathBuf {
    let home = home_dir();
    match mode {
        FolderMode::Home => home,
        FolderMode::Pictures => home.join("Pictures"),
        FolderMode::Music => home.join("Music"),
        FolderMode::Videos => home.join("Videos"),
    }
}

pub(crate) fn folder_entries_in(path: PathBuf, sort: FolderSort) -> Vec<FolderEntry> {
    let mut entries = Vec::new();
    let mut other_count = 0usize;
    let Ok(read_dir) = fs::read_dir(&path) else {
        return entries;
    };
    for entry in read_dir.flatten() {
        let entry_path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let kind = if entry.file_type().is_ok_and(|ty| ty.is_dir()) {
            FileKind::Directory
        } else {
            file_kind_for(&entry_path)
        };
        if kind == FileKind::Other {
            if other_count >= FOLDER_OTHER_ENTRY_LIMIT {
                continue;
            }
            other_count += 1;
        }
        entries.push(FolderEntry {
            name,
            path: entry_path,
            kind,
        });
        if entries.len() >= FOLDER_ENTRY_LIMIT {
            break;
        }
    }
    sort_folder_entries(&mut entries, sort);
    entries
}

pub(crate) fn sort_folder_entries(entries: &mut [FolderEntry], sort: FolderSort) {
    entries.sort_by(|a, b| {
        let base = (a.kind != FileKind::Directory)
            .cmp(&(b.kind != FileKind::Directory))
            .then((a.kind == FileKind::Other).cmp(&(b.kind == FileKind::Other)));
        if base != std::cmp::Ordering::Equal {
            return base;
        }
        match sort {
            FolderSort::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            FolderSort::Date => entry_modified_secs(b)
                .cmp(&entry_modified_secs(a))
                .then(a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            FolderSort::Size => entry_size(b)
                .cmp(&entry_size(a))
                .then(a.name.to_lowercase().cmp(&b.name.to_lowercase())),
        }
    });
}

pub(crate) fn entry_modified_secs(entry: &FolderEntry) -> u64 {
    fs::metadata(&entry.path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

pub(crate) fn entry_size(entry: &FolderEntry) -> u64 {
    fs::metadata(&entry.path)
        .map(|meta| meta.len())
        .unwrap_or(0)
}

/// The linuxonweb guest has posix_spawn but no fork. Opening the slave by name
/// after SETSID gives the shell a controlling terminal, including job control.
#[cfg(any(target_arch = "wasm32", test))]
fn spawn_guest_pty(cwd: &Path, cols: usize, rows: usize) -> AnyResult<(RawFd, libc::pid_t)> {
    use std::os::unix::ffi::OsStrExt;
    use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd, OwnedFd};
    let check = |rc: libc::c_int| -> std::io::Result<()> {
        if rc == 0 { Ok(()) } else { Err(std::io::Error::from_raw_os_error(rc)) }
    };
    let size = libc::winsize { ws_row: rows as u16, ws_col: cols as u16, ws_xpixel: 0, ws_ypixel: 0 };
    let (mut master, mut slave) = (-1, -1);
    let mut name = [0 as libc::c_char; 128];
    if unsafe { libc::openpty(&mut master, &mut slave, name.as_mut_ptr(), std::ptr::null(), &size) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    // Both ends close themselves on every early return.
    let (master, slave) = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
    let (lines, columns) = (rows.to_string(), cols.to_string());
    let fixed = [
        ("TERM", "xterm-256color"), ("COLORTERM", "truecolor"), ("LINES", lines.as_str()),
        ("COLUMNS", columns.as_str()), ("PS1", "$ "), ("ENV", "/dev/null"),
    ];
    let mut vars = Vec::new();
    for (key, value) in env::vars_os() {
        if !fixed.iter().any(|(name, _)| key == *name) {
            vars.push(CString::new([key.as_bytes(), b"=", value.as_bytes()].concat())?);
        }
    }
    for (key, value) in fixed {
        vars.push(CString::new(format!("{key}={value}"))?);
    }
    let mut envp: Vec<_> = vars.iter().map(|var| var.as_ptr() as *mut libc::c_char).collect();
    envp.push(std::ptr::null_mut());
    let argv = [c"/bin/sh".as_ptr() as *mut libc::c_char, c"-i".as_ptr() as *mut _, std::ptr::null_mut()];
    let cwd = CString::new(cwd.as_os_str().as_bytes())?;
    let mut pid = 0;
    unsafe {
        let mut attr = std::mem::zeroed();
        let mut actions = std::mem::zeroed();
        check(libc::posix_spawnattr_init(&mut attr))?;
        if let Err(error) = check(libc::posix_spawn_file_actions_init(&mut actions)) {
            libc::posix_spawnattr_destroy(&mut attr);
            return Err(error.into());
        }
        let spawned = (|| {
            check(libc::posix_spawnattr_setflags(&mut attr, libc::POSIX_SPAWN_SETSID as _))?;
            check(libc::posix_spawn_file_actions_addclose(&mut actions, master.as_raw_fd()))?;
            check(libc::posix_spawn_file_actions_addclose(&mut actions, slave.as_raw_fd()))?;
            check(libc::posix_spawn_file_actions_addopen(&mut actions, 0, name.as_ptr(), libc::O_RDWR, 0))?;
            check(libc::posix_spawn_file_actions_adddup2(&mut actions, 0, 1))?;
            check(libc::posix_spawn_file_actions_adddup2(&mut actions, 0, 2))?;
            check(libc::posix_spawn_file_actions_addchdir_np(&mut actions, cwd.as_ptr()))?;
            check(libc::posix_spawn(&mut pid, argv[0], &actions, &attr, argv.as_ptr(), envp.as_ptr()))
        })();
        libc::posix_spawn_file_actions_destroy(&mut actions);
        libc::posix_spawnattr_destroy(&mut attr);
        spawned?;
        let flags = libc::fcntl(master.as_raw_fd(), libc::F_GETFL);
        if flags >= 0 {
            libc::fcntl(master.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK);
        }
    }
    Ok((master.into_raw_fd(), pid))
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn spawn_terminal_pty(cwd: &Path, cols: usize, rows: usize) -> AnyResult<(RawFd, libc::pid_t)> {
    spawn_guest_pty(cwd, cols, rows)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn spawn_terminal_pty(cwd: &Path, cols: usize, rows: usize) -> AnyResult<(RawFd, libc::pid_t)> {
    let mut master: libc::c_int = -1;
    let mut slave: libc::c_int = -1;
    let mut winsize = libc::winsize {
        ws_row: rows as u16,
        ws_col: cols as u16,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    let rc = unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null(),
            &mut winsize,
        )
    };
    if rc != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let pid = unsafe { libc::fork() };
    if pid < 0 {
        unsafe {
            libc::close(master);
            libc::close(slave);
        }
        return Err(std::io::Error::last_os_error().into());
    }
    if pid == 0 {
        unsafe {
            libc::close(master);
            libc::setsid();
            libc::ioctl(slave, libc::TIOCSCTTY, 0);
            libc::dup2(slave, libc::STDIN_FILENO);
            libc::dup2(slave, libc::STDOUT_FILENO);
            libc::dup2(slave, libc::STDERR_FILENO);
            if slave > libc::STDERR_FILENO {
                libc::close(slave);
            }
        }
        let _ = env::set_current_dir(cwd);
        unsafe {
            env::set_var("TERM", "xterm-256color");
            env::set_var("COLORTERM", "truecolor");
            env::set_var("LINES", rows.to_string());
            env::set_var("COLUMNS", cols.to_string());
            env::set_var("PS1", "$ ");
            env::set_var("ENV", "/dev/null");
            env::set_var("BASH_ENV", "/dev/null");
        }
        let shell_c = CString::new("/bin/bash").unwrap();
        let arg1 = CString::new("--norc").unwrap();
        let arg2 = CString::new("--noprofile").unwrap();
        unsafe {
            libc::execlp(
                shell_c.as_ptr(),
                shell_c.as_ptr(),
                arg1.as_ptr(),
                arg2.as_ptr(),
                std::ptr::null::<libc::c_char>(),
            );
            libc::_exit(127);
        }
    }
    unsafe {
        libc::close(slave);
        let flags = libc::fcntl(master, libc::F_GETFL);
        if flags >= 0 {
            libc::fcntl(master, libc::F_SETFL, flags | libc::O_NONBLOCK);
        }
    }
    Ok((master, pid))
}

pub(crate) fn shell_quote(path: &Path) -> String {
    let text = path.to_string_lossy();
    format!("'{}'", text.replace('\'', "'\\''"))
}

pub(crate) fn file_kind_for(path: &std::path::Path) -> FileKind {
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "txt" | "md" | "rs" | "toml" | "json" | "yaml" | "yml" | "log" | "conf" | "ini" | "csv"
        | "html" | "css" | "js" | "ts" | "sh" => FileKind::Text,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" => FileKind::Image,
        "mp3" | "flac" | "ogg" | "wav" | "m4a" | "aac" => FileKind::Audio,
        "mp4" | "mkv" | "webm" | "mov" | "avi" => FileKind::Video,
        _ => FileKind::Other,
    }
}

pub(crate) fn home_dir() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

pub(crate) fn place_entries() -> Vec<PlaceEntry> {
    let home = home_dir();
    let mut places = vec![
        PlaceEntry {
            name: "Home".to_string(),
            path: home.clone(),
        },
        PlaceEntry {
            name: "Downloads".to_string(),
            path: home.join("Downloads"),
        },
        PlaceEntry {
            name: "Documents".to_string(),
            path: home.join("Documents"),
        },
        PlaceEntry {
            name: "Trash".to_string(),
            path: home.join(".local/share/Trash/files"),
        },
        PlaceEntry {
            name: "Root /".to_string(),
            path: PathBuf::from("/"),
        },
    ];
    if let Ok(entries) = fs::read_dir("/mnt") {
        for entry in entries.flatten().take(4) {
            let path = entry.path();
            if path.is_dir() {
                places.push(PlaceEntry {
                    name: format!("/mnt/{}", entry.file_name().to_string_lossy()),
                    path,
                });
            }
        }
    }
    if let Ok(entries) = fs::read_dir("/media") {
        for entry in entries.flatten().take(4) {
            let path = entry.path();
            if path.is_dir() {
                places.push(PlaceEntry {
                    name: format!("/media/{}", entry.file_name().to_string_lossy()),
                    path,
                });
            }
        }
    }
    places
}

pub(crate) fn compact_path(path: &std::path::Path, max_chars: usize) -> String {
    let text = path.to_string_lossy();
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let tail = text
            .chars()
            .rev()
            .take(max_chars.saturating_sub(3))
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<String>();
        format!("...{tail}")
    }
}

pub(crate) fn draw_reload_menu_icon(c: &mut Canvas, cx: i32, cy: i32, color: Color) {
    draw_arc(c, cx, cy, 6, 40.0, 320.0, 0, 2, color);
    let tip_x = cx + 4;
    let tip_y = cy + 4;
    draw_round_line(c, tip_x, tip_y, tip_x - 4, tip_y, 2, color);
    draw_round_line(c, tip_x, tip_y, tip_x, tip_y - 4, 2, color);
}

pub(crate) fn draw_info_menu_icon(c: &mut Canvas, cx: i32, cy: i32, color: Color) {
    draw_arc(c, cx, cy, 7, 0.0, 359.9, 0, 2, color);
    c.draw_circle(cx, cy - 3, 1, color);
    draw_round_line(c, cx, cy - 1, cx, cy + 3, 2, color);
}

#[cfg(test)]
mod launcher_tests {
    use super::*;
    #[test]
    fn files_and_about_are_reachable_for_compact_and_expanded_menus() {
        for h in [540, 410, 310, 235] {
            let step = launcher_step(h);
            assert_eq!(launcher_hit(h, 10), None);
            assert_eq!(launcher_hit(h, LAUNCHER_TOP + step / 2), Some(AppAction::Terminal));
            assert_eq!(launcher_hit(h, LAUNCHER_TOP + step + step / 2), Some(AppAction::Files));
            let last = LAUNCHER_TOP + 7 * step + step / 2;
            assert!(last < i32::from(h));
            assert_eq!(launcher_hit(h, last), Some(AppAction::About));
        }
    }
}

#[cfg(test)]
mod guest_pty_tests {
    use super::*;

    #[test]
    fn guest_shell_has_directory_size_and_controlling_terminal() {
        let (master, pid) = spawn_guest_pty(Path::new("/usr"), 91, 17).unwrap();
        let command = b"echo \"<$PWD $COLUMNS $LINES $TERM>\"; : </dev/tty && echo \"<tty>\"; stty size; exit\n";
        assert_eq!(unsafe { libc::write(master, command.as_ptr().cast(), command.len()) }, command.len() as isize);
        let (mut seen, start) = (Vec::new(), std::time::Instant::now());
        let done = |seen: &[u8]| {
            let text = String::from_utf8_lossy(seen);
            text.contains("</usr 91 17 xterm-256color>") && text.contains("\n<tty>") && text.contains("\n17 91")
        };
        while !done(&seen) && start.elapsed().as_secs() < 5 {
            let mut buf = [0u8; 4096];
            let n = unsafe { libc::read(master, buf.as_mut_ptr().cast(), buf.len()) };
            if n > 0 { seen.extend_from_slice(&buf[..n as usize]); }
            else { std::thread::sleep(std::time::Duration::from_millis(10)); }
        }
        unsafe {
            libc::close(master);
            libc::kill(pid, libc::SIGKILL);
            libc::waitpid(pid, std::ptr::null_mut(), 0);
        }
        assert!(done(&seen), "{}", String::from_utf8_lossy(&seen));
    }
}
