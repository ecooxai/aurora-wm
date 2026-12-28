//! The plain text editor used by the text window and the built-in viewer:
//! selection, undo, clipboard, find and replace, line numbers and safe saving.
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use rusttype::Font;

use crate::canvas::{Canvas, Color, INK, MINT_DARK, MUTED, measure_text};

pub const LINE_H: i32 = 18;
const FONT_SIZE: f32 = 13.0;
const STATUS_H: i32 = 24;
const BAR_ROW_H: i32 = 34;
const TAB_STOP: usize = 4;
const MENU: [&str; 4] = ["Cut", "Copy", "Paste", "Select all"];
const MENU_W: i32 = 120;
const MENU_ROW_H: i32 = 32;

/// Line and character column.
pub type Pos = (usize, usize);
/// x, y, width and height of the editor on its canvas.
pub type Rect = (i32, i32, i32, i32);

#[derive(Clone, Copy)]
pub struct TextSelection {
    /// Where the selection began; `end` follows the cursor.
    pub start: Pos,
    pub end: Pos,
}

struct Edit {
    at: Pos,
    removed: String,
    inserted: String,
    cursor: Pos,
    /// Undone and redone together with the edit before it.
    joined: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bar { Find, Replace, Line, Unsaved }

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action { Previous, Next, Replace, ReplaceAll, Go, Save, Discard, Close }

#[derive(Clone, Copy, PartialEq, Eq)]
enum Unit { Char, Word, Line }

/// What the window must do for the editor.
#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    None,
    Close,
    Copy(String),
    Paste,
    PastePrimary,
}

pub struct TextView {
    pub path: PathBuf,
    pub lines: Vec<String>,
    pub cursor: Pos,
    pub scroll: usize,
    pub dirty: bool,
    pub editable: bool,
    pub status: String,
    pub selection: Option<TextSelection>,
    pub bar: Option<Bar>,
    hscroll: usize,
    goal: Option<usize>,
    crlf: bool,
    tabs: bool,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    /// Undo depth that matches the file on disk.
    saved: Option<usize>,
    modified: Option<SystemTime>,
    overwrite: bool,
    find: String,
    with: String,
    line: String,
    second_field: bool,
    menu: Option<(i32, i32)>,
    last_click: Option<(Instant, Pos, u8)>,
    drag: Option<(Unit, Pos, Pos)>,
}

fn byte_at(line: &str, col: usize) -> usize {
    line.char_indices().nth(col).map_or(line.len(), |(at, _)| at)
}

fn length(line: &str) -> usize {
    line.chars().count()
}

/// Characters as drawn, and the drawn column of every character boundary.
fn expand(line: &str) -> (Vec<char>, Vec<usize>) {
    let mut shown = Vec::with_capacity(line.len());
    let mut columns = Vec::with_capacity(line.len() + 1);
    for ch in line.chars() {
        columns.push(shown.len());
        match ch {
            '\t' => {
                let width = TAB_STOP - shown.len() % TAB_STOP;
                shown.extend(std::iter::repeat_n(' ', width));
            }
            ch if ch.is_control() => shown.push(' '),
            ch => shown.push(ch),
        }
    }
    columns.push(shown.len());
    (shown, columns)
}

fn class(ch: char) -> u8 {
    if ch.is_whitespace() { 0 } else if ch.is_alphanumeric() || ch == '_' { 1 } else { 2 }
}

fn same(a: char, b: char, fold: bool) -> bool {
    a == b || fold && a.to_lowercase().eq(b.to_lowercase())
}

fn matches_in(line: &str, query: &[char], fold: bool) -> Vec<usize> {
    let chars: Vec<char> = line.chars().collect();
    let mut found = Vec::new();
    let mut at = 0;
    while !query.is_empty() && at + query.len() <= chars.len() {
        if chars[at..].iter().zip(query).all(|(a, b)| same(*a, *b, fold)) {
            found.push(at);
            at += query.len();
        } else {
            at += 1;
        }
    }
    found
}

/// Write beside the file and rename, so a full disk cannot truncate it. Links
/// and files owned by someone else are written in place to stay what they are.
fn write_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let path = &fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if let (Ok(meta), Some(dir)) = (fs::metadata(path), path.parent()) {
        let ours = meta.is_file() && meta.nlink() == 1 && meta.uid() == unsafe { libc::geteuid() }
            && fs::OpenOptions::new().write(true).open(path).is_ok();
        let temp = dir.join(format!(".aurora-save-{}", std::process::id()));
        if ours {
            let written = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temp)
                .and_then(|mut file| {
                    file.write_all(bytes)?;
                    // A file shared with another group must keep that group.
                    if file.metadata()?.gid() != meta.gid() {
                        std::os::unix::fs::fchown(&file, None, Some(meta.gid()))?;
                    }
                    file.set_permissions(meta.permissions())?;
                    file.sync_all()?;
                    fs::rename(&temp, path)
                });
            match written {
                Ok(()) => return Ok(()),
                Err(error) => {
                    if error.kind() != io::ErrorKind::AlreadyExists { let _ = fs::remove_file(&temp); }
                    if error.raw_os_error() == Some(libc::ENOSPC) { return Err(error); }
                }
            }
        }
    }
    let mut file = File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all().or_else(|error| if error.raw_os_error() == Some(libc::EINVAL) { Ok(()) } else { Err(error) })
}

impl TextView {
    pub fn open(path: &Path) -> Self {
        let modified = fs::metadata(path).and_then(|meta| meta.modified()).ok();
        let (text, problem) = match fs::read(path) {
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(text) => (text, None),
                // Saving would destroy the bytes that could not be shown.
                Err(error) => (String::from_utf8_lossy(error.as_bytes()).into_owned(),
                    Some("Not UTF-8 text: read-only".to_string())),
            },
            Err(error) => (String::new(), Some(format!("Cannot read: {error}"))),
        };
        let mut view = Self::from_text(path, text);
        view.editable = problem.is_none();
        view.status = problem.unwrap_or_default();
        view.modified = modified;
        view
    }

    /// Extracted text that cannot be written back.
    pub fn from_text(path: &Path, text: String) -> Self {
        let newlines = text.matches('\n').count();
        // Mixed endings stay in the text, so saving changes nothing else.
        let crlf = newlines > 0 && text.matches("\r\n").count() == newlines;
        let lines: Vec<String> = text.split('\n')
            .map(|line| if crlf { line.strip_suffix('\r').unwrap_or(line) } else { line }.to_string())
            .collect();
        Self {
            path: path.to_path_buf(),
            tabs: lines.iter().take(2000).any(|line| line.starts_with('\t')),
            lines, crlf,
            cursor: (0, 0), scroll: 0, dirty: false, editable: false, status: String::new(),
            selection: None, bar: None, hscroll: 0, goal: None, undo: Vec::new(), redo: Vec::new(),
            saved: Some(0), modified: None, overwrite: false, find: String::new(), with: String::new(),
            line: String::new(), second_field: false, menu: None, last_click: None, drag: None,
        }
    }

    pub fn save(&mut self) {
        if !self.editable { return; }
        let on_disk = fs::metadata(&self.path).and_then(|meta| meta.modified()).ok();
        if on_disk.is_some() && on_disk != self.modified && !self.overwrite {
            self.overwrite = true;
            self.status = "Changed on disk: save again to overwrite".into();
            return;
        }
        let text = self.lines.join(if self.crlf { "\r\n" } else { "\n" });
        match write_file(&self.path, text.as_bytes()) {
            Ok(()) => {
                self.modified = fs::metadata(&self.path).and_then(|meta| meta.modified()).ok();
                self.overwrite = false;
                self.saved = Some(self.undo.len());
                self.dirty = false;
                self.status = "Saved".into();
            }
            Err(error) => self.status = format!("Save failed: {error}"),
        }
    }

    /// True when the view may go away; otherwise asks about unsaved changes.
    pub fn may_close(&mut self) -> bool {
        if self.dirty { self.bar = Some(Bar::Unsaved); }
        !self.dirty
    }

    // ------------------------------------------------------------ editing

    fn text_between(&self, start: Pos, end: Pos) -> String {
        let (first, last) = (&self.lines[start.0], &self.lines[end.0]);
        if start.0 == end.0 {
            return first[byte_at(first, start.1)..byte_at(first, end.1)].to_string();
        }
        let mut text = first[byte_at(first, start.1)..].to_string();
        for line in &self.lines[start.0 + 1..end.0] {
            text.push('\n');
            text.push_str(line);
        }
        text.push('\n');
        text.push_str(&last[..byte_at(last, end.1)]);
        text
    }

    fn end_of(at: Pos, text: &str) -> Pos {
        match text.rfind('\n') {
            Some(last) => (at.0 + text.matches('\n').count(), length(&text[last + 1..])),
            None => (at.0, at.1 + length(text)),
        }
    }

    fn splice(&mut self, start: Pos, end: Pos, text: &str) {
        let tail = self.lines[end.0][byte_at(&self.lines[end.0], end.1)..].to_string();
        let mut joined = self.lines[start.0][..byte_at(&self.lines[start.0], start.1)].to_string();
        joined.push_str(text);
        joined.push_str(&tail);
        if start.0 == end.0 && !text.contains('\n') {
            self.lines[start.0] = joined;
        } else {
            self.lines.splice(start.0..=end.0, joined.split('\n').map(str::to_string));
        }
    }

    /// The one way text changes: recorded for undo, cursor after the new text.
    fn replace(&mut self, start: Pos, end: Pos, text: &str, joined: bool) {
        if !self.editable || start == end && text.is_empty() { return; }
        let removed = self.text_between(start, end);
        self.splice(start, end, text);
        if self.saved.is_some_and(|depth| depth > self.undo.len()) { self.saved = None; }
        self.redo.clear();
        let typed = removed.is_empty() && !joined && length(text) == 1 && text != "\n";
        let at_save = self.saved == Some(self.undo.len());
        match self.undo.last_mut() {
            // A typed word undoes as one step.
            Some(last) if typed && !at_save && last.removed.is_empty() && !last.inserted.contains('\n')
                && Self::end_of(last.at, &last.inserted) == start
                && !(text.starts_with(char::is_whitespace) && !last.inserted.ends_with(char::is_whitespace))
                => last.inserted.push_str(text),
            _ => self.undo.push(Edit {
                at: start, removed, inserted: text.to_string(), cursor: self.cursor, joined,
            }),
        }
        self.cursor = Self::end_of(start, text);
        self.selection = None;
        self.goal = None;
        self.dirty = self.saved != Some(self.undo.len());
        self.status.clear();
    }

    pub fn undo(&mut self) {
        while let Some(edit) = self.undo.pop() {
            self.splice(edit.at, Self::end_of(edit.at, &edit.inserted), &edit.removed);
            self.cursor = edit.cursor;
            let more = edit.joined;
            self.redo.push(edit);
            if !more { break; }
        }
        self.after_history();
    }

    pub fn redo(&mut self) {
        while let Some(edit) = self.redo.pop() {
            self.splice(edit.at, Self::end_of(edit.at, &edit.removed), &edit.inserted);
            self.cursor = Self::end_of(edit.at, &edit.inserted);
            self.undo.push(edit);
            if !self.redo.last().is_some_and(|next| next.joined) { break; }
        }
        self.after_history();
    }

    fn after_history(&mut self) {
        self.selection = None;
        self.goal = None;
        self.dirty = self.saved != Some(self.undo.len());
    }

    fn range(&self) -> Option<(Pos, Pos)> {
        let TextSelection { start, end } = self.selection?;
        (start != end).then(|| (start.min(end), start.max(end)))
    }

    pub fn selected_text(&self) -> Option<String> {
        self.range().map(|(start, end)| self.text_between(start, end))
    }

    /// Typed or pasted text, into the open field or over the selection.
    pub fn insert_text(&mut self, text: &str) {
        if let Some(bar) = self.bar {
            let line = text.lines().next().unwrap_or("");
            match bar {
                Bar::Line => self.line.extend(line.chars().filter(char::is_ascii_digit)),
                Bar::Unsaved => {}
                _ => self.field().push_str(line),
            }
            return;
        }
        let (start, end) = self.range().unwrap_or((self.cursor, self.cursor));
        self.replace(start, end, &text.replace("\r\n", "\n"), false);
    }

    fn erase(&mut self, to: Pos) {
        let (start, end) = self.range().unwrap_or((self.cursor.min(to), self.cursor.max(to)));
        self.replace(start, end, "", false);
    }

    fn newline(&mut self) {
        let (at, _) = self.range().unwrap_or((self.cursor, self.cursor));
        let indent: String = self.lines[at.0].chars().take(at.1)
            .take_while(|ch| matches!(ch, ' ' | '\t')).collect();
        self.insert_text(&format!("\n{indent}"));
    }

    fn indent(&mut self, out: bool) {
        let step = if self.tabs { "\t".to_string() } else { " ".repeat(TAB_STOP) };
        let selected = self.range();
        let (first, mut last) = selected.map_or((self.cursor.0, self.cursor.0), |(a, b)| (a.0, b.0));
        if !out && first == last { return self.insert_text(&step); }
        // A selection ending at the start of a line does not include it.
        if selected.is_some_and(|(_, end)| end.1 == 0) { last -= 1; }
        let cursor = self.cursor;
        let mut joined = false;
        for row in first..=last {
            let line = &self.lines[row];
            if out {
                let width = if line.starts_with('\t') { 1 } else {
                    line.chars().take(TAB_STOP).take_while(|ch| *ch == ' ').count()
                };
                if width == 0 { continue; }
                self.replace((row, 0), (row, width), "", joined);
            } else if !line.is_empty() {
                self.replace((row, 0), (row, 0), &step, joined);
            } else {
                continue;
            }
            joined = true;
        }
        if selected.is_some() {
            let end = (last, length(&self.lines[last]));
            self.selection = Some(TextSelection { start: (first, 0), end });
            self.cursor = end;
        } else {
            self.cursor = (cursor.0, cursor.1.min(length(&self.lines[cursor.0])));
        }
    }

    // ------------------------------------------------------------ moving

    fn left(&self, (line, col): Pos) -> Pos {
        if col > 0 { (line, col - 1) }
        else if line > 0 { (line - 1, length(&self.lines[line - 1])) }
        else { (0, 0) }
    }

    fn right(&self, (line, col): Pos) -> Pos {
        if col < length(&self.lines[line]) { (line, col + 1) }
        else if line + 1 < self.lines.len() { (line + 1, 0) }
        else { (line, col) }
    }

    fn word_left(&self, from: Pos) -> Pos {
        if from.1 == 0 { return self.left(from); }
        let before: Vec<char> = self.lines[from.0].chars().take(from.1).collect();
        let mut at = before.len();
        while at > 0 && class(before[at - 1]) == 0 { at -= 1; }
        let kind = at.checked_sub(1).map(|last| class(before[last]));
        while at > 0 && Some(class(before[at - 1])) == kind { at -= 1; }
        (from.0, at)
    }

    fn word_right(&self, from: Pos) -> Pos {
        let chars: Vec<char> = self.lines[from.0].chars().collect();
        let mut at = from.1;
        if at >= chars.len() { return self.right(from); }
        let kind = class(chars[at]);
        while at < chars.len() && class(chars[at]) == kind { at += 1; }
        while at < chars.len() && class(chars[at]) == 0 { at += 1; }
        (from.0, at)
    }

    fn vertical(&mut self, down: bool, count: usize) -> Pos {
        let goal = *self.goal.get_or_insert(self.cursor.1);
        let line = if down { (self.cursor.0 + count).min(self.lines.len() - 1) }
            else { self.cursor.0.saturating_sub(count) };
        (line, goal.min(length(&self.lines[line])))
    }

    fn move_to(&mut self, to: Pos, extend: bool) {
        self.selection = extend.then(|| TextSelection {
            start: self.selection.map_or(self.cursor, |selection| selection.start), end: to,
        });
        self.cursor = to;
    }

    fn select(&mut self, start: Pos, end: Pos) {
        self.selection = Some(TextSelection { start, end });
        self.cursor = end;
        self.goal = None;
    }

    fn select_all(&mut self) {
        let last = self.lines.len() - 1;
        self.select((0, 0), (last, length(&self.lines[last])));
    }

    fn unit_bounds(&self, unit: Unit, at: Pos) -> (Pos, Pos) {
        let chars: Vec<char> = self.lines[at.0].chars().collect();
        match unit {
            Unit::Char => (at, at),
            Unit::Line => ((at.0, 0), if at.0 + 1 < self.lines.len() { (at.0 + 1, 0) } else { (at.0, chars.len()) }),
            Unit::Word => {
                let Some(kind) = chars.get(at.1.min(chars.len().saturating_sub(1))).map(|ch| class(*ch)) else { return (at, at); };
                let (mut start, mut end) = (at.1.min(chars.len() - 1), at.1);
                while start > 0 && class(chars[start - 1]) == kind { start -= 1; }
                while end < chars.len() && class(chars[end]) == kind { end += 1; }
                ((at.0, start), (at.0, end))
            }
        }
    }

    // ------------------------------------------------------------ find

    fn field(&mut self) -> &mut String {
        match self.bar {
            Some(Bar::Line) => &mut self.line,
            Some(Bar::Replace) if self.second_field => &mut self.with,
            _ => &mut self.find,
        }
    }

    pub fn open_bar(&mut self, bar: Bar) {
        self.menu = None;
        if bar == Bar::Line { self.line.clear(); }
        if matches!(bar, Bar::Find | Bar::Replace) {
            if let Some(text) = self.selected_text().filter(|text| !text.contains('\n')) { self.find = text; }
        }
        self.second_field = false;
        self.bar = Some(bar);
    }

    /// A query without capitals also matches capitals.
    fn query(&self) -> (Vec<char>, bool) {
        (self.find.chars().collect(), !self.find.chars().any(char::is_uppercase))
    }

    fn find_next(&mut self, backwards: bool) -> bool {
        let (query, fold) = self.query();
        if query.is_empty() { return false; }
        let count = self.lines.len();
        let (start, end) = self.range().unwrap_or((self.cursor, self.cursor));
        // The starting line is searched twice: its rest first, its beginning last.
        for step in 0..=count {
            let line = if backwards { (start.0 + count - step % count) % count } else { (end.0 + step) % count };
            let found = matches_in(&self.lines[line], &query, fold);
            let hit = if backwards {
                found.into_iter().rev().find(|col| step > 0 || *col < start.1)
            } else {
                found.into_iter().find(|col| step > 0 || *col >= end.1)
            };
            if let Some(col) = hit {
                self.select((line, col), (line, col + query.len()));
                self.status.clear();
                return true;
            }
        }
        self.status = "Not found".into();
        false
    }

    fn replace_next(&mut self) {
        let (query, fold) = self.query();
        let current = self.selected_text().is_some_and(|text|
            length(&text) == query.len() && text.chars().zip(&query).all(|(a, b)| same(a, *b, fold)));
        if current && !query.is_empty() {
            let (start, end) = self.range().unwrap_or((self.cursor, self.cursor));
            let with = self.with.clone();
            self.replace(start, end, &with, false);
        }
        self.find_next(false);
    }

    fn replace_all(&mut self) {
        if !self.editable { return; }
        let (query, fold) = self.query();
        let with = self.with.clone();
        let mut count = 0;
        for line in 0..self.lines.len() {
            for col in matches_in(&self.lines[line], &query, fold).into_iter().rev() {
                self.replace((line, col), (line, col + query.len()), &with, count > 0);
                count += 1;
            }
        }
        self.status = format!("{count} replaced");
    }

    fn act(&mut self, action: Action) -> Request {
        match action {
            Action::Previous => { self.find_next(true); }
            Action::Next => { self.find_next(false); }
            Action::Replace => self.replace_next(),
            Action::ReplaceAll => self.replace_all(),
            Action::Go => {
                if let Ok(line) = self.line.parse::<usize>() {
                    let line = line.clamp(1, self.lines.len()) - 1;
                    self.move_to((line, 0), false);
                }
                self.bar = None;
            }
            Action::Save => {
                self.save();
                if !self.dirty { return Request::Close; }
            }
            Action::Discard => return Request::Close,
            Action::Close => self.bar = None,
        }
        Request::None
    }

    // ------------------------------------------------------------ input

    pub fn key(&mut self, keysym: u32, shift: bool, ctrl: bool, rect: Rect) -> Request {
        self.menu = None;
        let request = self.key_action(keysym, shift, ctrl, rect);
        self.show_cursor(rect);
        request
    }

    fn key_action(&mut self, keysym: u32, shift: bool, ctrl: bool, rect: Rect) -> Request {
        let letter = char::from_u32(keysym).filter(|_| ctrl).map(|ch| ch.to_ascii_lowercase());
        match letter {
            Some('s') => { self.save(); return Request::None; }
            Some('f') => { self.open_bar(Bar::Find); return Request::None; }
            Some('h' | 'r') if self.editable => { self.open_bar(Bar::Replace); return Request::None; }
            Some('g') => { self.open_bar(Bar::Line); return Request::None; }
            Some('v') => return if self.editable || self.bar.is_some() { Request::Paste } else { Request::None },
            Some('w' | 'q') => return if self.may_close() { Request::Close } else { Request::None },
            _ => {}
        }
        if keysym == 0xffc0 { self.find_next(shift); return Request::None; } // F3
        if let Some(bar) = self.bar {
            match keysym {
                0xff1b => self.bar = None,
                0xff0d | 0xff8d => return self.act(match bar {
                    Bar::Line => Action::Go,
                    Bar::Unsaved => Action::Save,
                    Bar::Replace if self.second_field => if ctrl { Action::ReplaceAll } else { Action::Replace },
                    _ => if shift { Action::Previous } else { Action::Next },
                }),
                0xff09 | 0xfe20 if bar == Bar::Replace => self.second_field = !self.second_field,
                0xff08 if bar != Bar::Unsaved => { self.field().pop(); }
                _ if ctrl => {}
                _ => if let Some(ch) = typed(keysym) { self.insert_text(&ch.to_string()); }
            }
            return Request::None;
        }
        let page = self.rows(rect).saturating_sub(1).max(1);
        let vertical = matches!(keysym, 0xff52 | 0xff54 | 0xff55 | 0xff56 | 0xff97 | 0xff99);
        if !vertical { self.goal = None; }
        let to = match keysym {
            0xff51 | 0xff96 => match self.range().filter(|_| !shift && !ctrl) {
                Some((start, _)) => start,
                None if ctrl => self.word_left(self.cursor),
                None => self.left(self.cursor),
            },
            0xff53 | 0xff98 => match self.range().filter(|_| !shift && !ctrl) {
                Some((_, end)) => end,
                None if ctrl => self.word_right(self.cursor),
                None => self.right(self.cursor),
            },
            0xff52 | 0xff97 => self.vertical(false, 1),
            0xff54 | 0xff99 => self.vertical(true, 1),
            0xff55 => self.vertical(false, page),
            0xff56 => self.vertical(true, page),
            0xff50 | 0xff95 if ctrl => (0, 0),
            0xff57 | 0xff9c if ctrl => (self.lines.len() - 1, length(&self.lines[self.lines.len() - 1])),
            0xff50 | 0xff95 => {
                let text = self.lines[self.cursor.0].chars().take_while(|ch| ch.is_whitespace()).count();
                (self.cursor.0, if self.cursor.1 == text { 0 } else { text })
            }
            0xff57 | 0xff9c => (self.cursor.0, length(&self.lines[self.cursor.0])),
            _ => {
                match keysym {
                    0xff1b => return if self.may_close() { Request::Close } else { Request::None },
                    0xff63 if ctrl => return self.menu_action(1),
                    0xff63 if shift && self.editable => return Request::Paste,
                    0xffff if shift => return self.menu_action(0),
                    0xff0d | 0xff8d => self.newline(),
                    0xff08 => self.erase(if ctrl { self.word_left(self.cursor) } else { self.left(self.cursor) }),
                    0xffff | 0xff9f => self.erase(if ctrl { self.word_right(self.cursor) } else { self.right(self.cursor) }),
                    0xff09 if !ctrl => self.indent(shift),
                    0xfe20 => self.indent(true),
                    _ => match letter {
                        Some('a') => self.select_all(),
                        Some('c') => return self.menu_action(1),
                        Some('x') => return self.menu_action(0),
                        Some('z') if shift => self.redo(),
                        Some('z') => self.undo(),
                        Some('y') => self.redo(),
                        Some(_) => {}
                        None => if let Some(ch) = typed(keysym) { self.insert_text(&ch.to_string()); }
                    },
                }
                return Request::None;
            }
        };
        self.move_to(to, shift);
        Request::None
    }

    fn menu_action(&mut self, row: usize) -> Request {
        match row {
            0 | 1 => {
                let Some(text) = self.selected_text() else { return Request::None; };
                if row == 0 && self.editable { self.erase(self.cursor); }
                return Request::Copy(text);
            }
            2 if self.editable => return Request::Paste,
            3 => self.select_all(),
            _ => {}
        }
        Request::None
    }

    pub fn wheel(&mut self, down: bool) {
        self.scroll = if down { (self.scroll + 3).min(self.lines.len().saturating_sub(4)) }
            else { self.scroll.saturating_sub(3) };
    }

    pub fn press(&mut self, x: i32, y: i32, button: u8, shift: bool, rect: Rect, font: &Font<'static>) -> Request {
        if let Some((mx, my)) = self.menu.take() {
            if button == 1 && (mx..mx + MENU_W).contains(&x) && y >= my {
                let row = ((y - my) / MENU_ROW_H) as usize;
                if row < MENU.len() { return self.menu_action(row); }
            }
            if button == 1 { return Request::None; }
        }
        let bar_y = rect.1 + rect.3 - STATUS_H - self.bar_height();
        if y >= bar_y {
            if button != 1 || y >= rect.1 + rect.3 - STATUS_H { return Request::None; }
            let row = (y - bar_y) / BAR_ROW_H;
            let hit = self.buttons(rect).into_iter()
                .find(|(_, _, r, bx, bw)| *r == row && (*bx..bx + bw).contains(&x));
            return match hit {
                Some((action, ..)) => {
                    let request = self.act(action);
                    self.show_cursor(rect);
                    request
                }
                None => { self.second_field = row == 1; Request::None }
            };
        }
        let at = self.position_at(x, y, rect, font);
        match button {
            1 => {
                let count = match self.last_click {
                    Some((when, pos, count)) if pos == at && when.elapsed() < Duration::from_millis(400) => count % 3 + 1,
                    _ => 1,
                };
                self.last_click = Some((Instant::now(), at, count));
                self.goal = None;
                if shift && count == 1 {
                    let start = self.selection.map_or(self.cursor, |selection| selection.start);
                    self.drag = Some((Unit::Char, start, start));
                    self.move_to(at, true);
                } else {
                    let unit = match count { 1 => Unit::Char, 2 => Unit::Word, _ => Unit::Line };
                    let (start, end) = self.unit_bounds(unit, at);
                    self.select(start, end);
                    self.drag = Some((unit, start, end));
                }
            }
            2 if self.editable => {
                self.move_to(at, false);
                return Request::PastePrimary;
            }
            3 => {
                if !self.range().is_some_and(|(start, end)| (start..end).contains(&at)) { self.move_to(at, false); }
                self.menu = Some((x.min(rect.0 + rect.2 - MENU_W - 4).max(rect.0),
                    y.min(rect.1 + rect.3 - MENU_ROW_H * MENU.len() as i32 - 4).max(rect.1)));
            }
            _ => {}
        }
        Request::None
    }

    /// Returns whether the selection moved.
    pub fn motion(&mut self, x: i32, y: i32, rect: Rect, font: &Font<'static>) -> bool {
        let Some((unit, first, last)) = self.drag else { return false; };
        if y < rect.1 { self.scroll = self.scroll.saturating_sub(1); }
        if y >= rect.1 + self.rows(rect) as i32 * LINE_H { self.scroll = (self.scroll + 1).min(self.lines.len().saturating_sub(4)); }
        let (start, end) = self.unit_bounds(unit, self.position_at(x, y, rect, font));
        if start < first { self.select(last, start); } else { self.select(first, end.max(last)); }
        true
    }

    /// Ends a drag, returning the text it selected.
    pub fn release(&mut self) -> Option<String> {
        self.drag.take().and_then(|_| self.selected_text())
    }

    // ------------------------------------------------------------ layout

    fn bar_height(&self) -> i32 {
        match self.bar { None => 0, Some(Bar::Replace) => BAR_ROW_H * 2, Some(_) => BAR_ROW_H }
    }

    fn rows(&self, rect: Rect) -> usize {
        ((rect.3 - STATUS_H - self.bar_height() - 6) / LINE_H).max(1) as usize
    }

    fn gutter(&self) -> i32 {
        18 + 8 * self.lines.len().max(100).ilog10() as i32 + 8
    }

    /// Characters that surely cover the width; wide ones are cut at the edge.
    fn columns(&self, rect: Rect) -> usize {
        ((rect.2 - self.gutter() - 8) / 7).max(4) as usize
    }

    pub fn show_cursor(&mut self, rect: Rect) {
        let rows = self.rows(rect);
        if self.cursor.0 < self.scroll { self.scroll = self.cursor.0; }
        else if self.cursor.0 >= self.scroll + rows { self.scroll = self.cursor.0 + 1 - rows; }
        let (shown, columns) = expand(&self.lines[self.cursor.0]);
        let col = columns[self.cursor.1.min(columns.len() - 1)];
        // Two cells for each wide character, in 8 pixel cells.
        let cells = |from: usize| shown[from.min(col)..col].iter()
            .map(|ch| if *ch as u32 >= 0x1100 { 2 } else { 1 }).sum::<usize>();
        let room = (((rect.2 - self.gutter() - 16) / 8).max(4)) as usize;
        if col < self.hscroll { self.hscroll = col.saturating_sub(4); }
        if cells(0) <= room { self.hscroll = 0; }
        if col.saturating_sub(self.hscroll) > room { self.hscroll = col - room; }
        while cells(self.hscroll) > room { self.hscroll += 1; }
    }

    fn position_at(&self, x: i32, y: i32, rect: Rect, font: &Font<'static>) -> Pos {
        let row = (y - rect.1 - 4).div_euclid(LINE_H).clamp(0, self.rows(rect) as i32 - 1) as usize;
        let line = (self.scroll + row).min(self.lines.len() - 1);
        let (shown, columns) = expand(&self.lines[line]);
        let x = x - rect.0 - self.gutter();
        let (mut previous, mut text) = (0, String::new());
        let mut col = columns.partition_point(|at| *at < self.hscroll).min(columns.len() - 1);
        while col + 1 < columns.len() {
            text.extend(&shown[columns[col].max(self.hscroll)..columns[col + 1]]);
            let next = measure_text(font, &text, FONT_SIZE);
            if x < (previous + next) / 2 { break; }
            previous = next;
            col += 1;
            if text.len() > 4096 { break; }
        }
        (line, col)
    }

    /// Action, label, bar row, x and width.
    fn buttons(&self, rect: Rect) -> Vec<(Action, &'static str, i32, i32, i32)> {
        let rows: &[&[(Action, &'static str, i32)]] = match self.bar {
            None => &[],
            Some(Bar::Find) => &[&[(Action::Previous, "Prev", 44), (Action::Next, "Next", 44), (Action::Close, "×", 26)]],
            Some(Bar::Replace) => &[
                &[(Action::Previous, "Prev", 44), (Action::Next, "Next", 44), (Action::Close, "×", 26)],
                &[(Action::Replace, "Replace", 62), (Action::ReplaceAll, "All", 56)],
            ],
            Some(Bar::Line) => &[&[(Action::Go, "Go", 44), (Action::Close, "×", 26)]],
            Some(Bar::Unsaved) => &[&[(Action::Save, "Save", 48), (Action::Discard, "Discard", 62), (Action::Close, "Cancel", 56)]],
        };
        let mut out = Vec::new();
        for (row, buttons) in rows.iter().enumerate() {
            let mut x = rect.0 + rect.2 - 6;
            for (action, label, width) in buttons.iter().rev() {
                x -= width + 4;
                out.push((*action, *label, row as i32, x, *width));
            }
        }
        out
    }

    pub fn draw(&self, c: &mut Canvas, rect: Rect, mono: &Font<'static>, bold: &Font<'static>, focused: bool) {
        let (rx, ry, rw, rh) = rect;
        let left = rx + self.gutter();
        let columns = self.columns(rect);
        let selected = self.range();
        c.draw_rect(rx, ry, self.gutter() - 8, rh, Color::rgba(176, 198, 210, 45));
        for (row, line) in self.lines.iter().enumerate().skip(self.scroll).take(self.rows(rect)) {
            let y = ry + 6 + (row - self.scroll) as i32 * LINE_H;
            let (shown, at) = expand(line);
            let from = self.hscroll.min(shown.len());
            let to = (from + columns).min(shown.len());
            let x_of = |col: usize| left + measure_text(mono,
                &shown[from..at[col.min(at.len() - 1)].clamp(from, to)].iter().collect::<String>(), FONT_SIZE);
            if self.editable && focused && row == self.cursor.0 {
                c.draw_rect(rx, y - 2, rw, LINE_H, Color::rgba(116, 213, 198, 40));
            }
            if let Some((start, end)) = selected.filter(|(start, end)| (start.0..=end.0).contains(&row)) {
                let first = x_of(if row == start.0 { start.1 } else { 0 });
                // A selected line break shows as a sliver.
                let last = if row == end.0 { x_of(end.1) } else { x_of(usize::MAX) + 5 };
                c.draw_rect(first, y - 2, last - first, LINE_H, Color::rgba(73, 156, 231, 105));
            }
            let number = (row + 1).to_string();
            c.draw_text(mono, &number, left - 12 - measure_text(mono, &number, 11.0), y + 1, 11.0, MUTED);
            c.draw_text(mono, &shown[from..to].iter().collect::<String>(), left, y, FONT_SIZE, INK);
            if focused && self.bar.is_none() && row == self.cursor.0 {
                c.draw_rect(x_of(self.cursor.1), y - 2, 2, LINE_H - 1, MINT_DARK);
            }
        }
        let panel = Color::rgb(236, 245, 250);
        let status_y = ry + rh - STATUS_H;
        let bar_y = status_y - self.bar_height();
        c.draw_rect(rx, bar_y, rw, ry + rh - bar_y, panel);
        c.draw_rect(rx, bar_y, rw, 1, Color::rgba(176, 198, 210, 120));
        let place = format!("Ln {}, Col {}  {}", self.cursor.0 + 1, self.cursor.1 + 1, if self.crlf { "CRLF" } else { "LF" });
        let place_w = measure_text(bold, &place, 11.0);
        c.draw_text(bold, &place, rx + rw - place_w - 10, status_y + 5, 11.0, MUTED);
        let room = ((rw - place_w - 30) / 7).max(0) as usize;
        c.draw_text(bold, &crate::canvas::compact(&self.status, room), rx + 10, status_y + 5, 11.0, MINT_DARK);

        let buttons = self.buttons(rect);
        let fields: [(&str, &str); 2] = match self.bar {
            Some(Bar::Line) => [("Line", &self.line), ("", "")],
            Some(Bar::Unsaved) => [("Unsaved changes", ""), ("", "")],
            _ => [("Find", &self.find), ("With", &self.with)],
        };
        for row in 0..self.bar_height() / BAR_ROW_H {
            let (label, value) = fields[row as usize];
            let y = bar_y + row * BAR_ROW_H + 4;
            c.draw_text(bold, label, rx + 10, y + 6, 12.0, INK);
            if self.bar == Some(Bar::Unsaved) { continue; }
            let end = buttons.iter().filter(|button| button.2 == row).map(|button| button.3).min().unwrap_or(rx + rw);
            let (x, width) = (rx + 46, (end - rx - 54).max(20));
            c.draw_round_rect(x, y, width, 26, 7, Color::rgb(255, 255, 255));
            // Show the end of a long value, where typing happens.
            let mut value: Vec<char> = value.chars().collect();
            value.drain(..value.len().saturating_sub(((width - 14) / 8).max(1) as usize));
            let value: String = value.into_iter().collect();
            c.draw_text(mono, &value, x + 6, y + 6, 12.0, INK);
            if self.second_field == (row == 1) {
                c.draw_rect(x + 7 + measure_text(mono, &value, 12.0), y + 5, 2, 16, MINT_DARK);
            }
        }
        for (_, label, row, x, width) in buttons {
            let y = bar_y + row * BAR_ROW_H + 4;
            c.draw_round_rect(x, y, width, 26, 8, Color::rgba(116, 213, 198, 150));
            c.draw_text_center(bold, label, x + width / 2, y + 6, 12.0, MINT_DARK);
        }
        if let Some((x, y)) = self.menu {
            c.draw_round_rect(x - 1, y - 1, MENU_W + 2, MENU_ROW_H * MENU.len() as i32 + 2, 9, Color::rgb(176, 198, 210));
            c.draw_round_rect(x, y, MENU_W, MENU_ROW_H * MENU.len() as i32, 8, Color::rgb(255, 255, 255));
            for (row, label) in MENU.iter().enumerate() {
                let usable = match row { 0 => self.editable && selected.is_some(), 1 => selected.is_some(), 2 => self.editable, _ => true };
                c.draw_text(bold, label, x + 14, y + 9 + row as i32 * MENU_ROW_H, 12.0, if usable { INK } else { MUTED });
            }
        }
    }
}

/// The character a keysym types.
fn typed(keysym: u32) -> Option<char> {
    match keysym {
        0x20..=0x7e | 0xa0..=0xff => char::from_u32(keysym),
        0xffaa..=0xffb9 => char::from_u32(keysym - 0xff80), // keypad
        0x0100_0100..=0x0110_ffff => char::from_u32(keysym - 0x0100_0000),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECT: Rect = (0, 40, 600, 400);

    fn view(text: &str) -> TextView {
        let mut view = TextView::from_text(Path::new("/nonexistent/note.txt"), text.into());
        view.editable = true;
        view
    }

    fn text(view: &TextView) -> String { view.lines.join("\n") }

    fn keys(view: &mut TextView, keys: &str) {
        for ch in keys.chars() { view.key(if ch == '\n' { 0xff0d } else { ch as u32 }, false, false, RECT); }
    }

    #[test]
    fn typing_undoes_by_word_and_tracks_the_saved_state() {
        let mut v = view("");
        keys(&mut v, "  hi you\nx");
        assert_eq!(text(&v), "  hi you\n  x"); // indentation is kept
        assert!(v.dirty);
        for _ in 0..2 { v.undo(); }
        assert_eq!(text(&v), "  hi you");
        v.undo();
        assert_eq!(text(&v), "  hi");
        while v.dirty { v.undo(); }
        assert_eq!(text(&v), "");
        for _ in 0..9 { v.redo(); }
        assert_eq!((text(&v).as_str(), v.cursor), ("  hi you\n  x", (1, 3)));
    }

    #[test]
    fn selection_is_replaced_cut_and_restored() {
        let mut v = view("one two\n日本語\nend");
        v.key(0xff53, true, true, RECT); // Ctrl+Shift+Right
        assert_eq!(v.selected_text().as_deref(), Some("one "));
        v.key(0xff54, true, false, RECT);
        assert_eq!(v.selected_text().as_deref(), Some("one two\n日本語"));
        assert_eq!(v.key('x' as u32, false, true, RECT), Request::Copy("one two\n日本語".into()));
        assert_eq!(text(&v), "\nend");
        v.undo();
        v.key('a' as u32, false, true, RECT);
        v.insert_text("a\r\nb");
        assert_eq!((text(&v).as_str(), v.cursor), ("a\nb", (1, 1)));
        v.key(0xff08, false, false, RECT);
        v.key(0xff08, false, false, RECT);
        v.key(0xff08, false, true, RECT);
        assert_eq!(text(&v), "");
    }

    #[test]
    fn find_wraps_and_replace_all_is_one_undo_step() {
        let mut v = view("Cat cat\ndog\ncatcat");
        v.key('h' as u32, false, true, RECT);
        keys(&mut v, "cat\n");
        assert_eq!(v.range(), Some(((0, 0), (0, 3))));
        v.find_next(true);
        assert_eq!(v.range(), Some(((2, 3), (2, 6))));
        v.find_next(false);
        assert_eq!(v.range(), Some(((0, 0), (0, 3))));
        v.key(0xff09, false, false, RECT);
        keys(&mut v, "cats");
        v.replace_all();
        assert_eq!(text(&v), "cats cats\ndog\ncatscats");
        v.undo();
        assert_eq!(text(&v), "Cat cat\ndog\ncatcat");
        v.redo();
        assert_eq!(text(&v), "cats cats\ndog\ncatscats");
    }

    #[test]
    fn indents_selected_lines_and_back() {
        let mut v = view("a\n\nb\nc");
        v.select((0, 0), (3, 0));
        v.indent(false);
        assert_eq!(text(&v), "    a\n\n    b\nc");
        v.indent(true);
        assert_eq!(text(&v), "a\n\nb\nc");
    }

    #[test]
    fn saving_keeps_line_endings_and_mode_and_guards_foreign_changes() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("aurora-edit-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("a.txt");
        fs::write(&path, "one\r\ntwo\r\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o750)).unwrap();
        let mut v = TextView::open(&path);
        keys(&mut v, "X");
        assert_eq!(v.key(0xff1b, false, false, RECT), Request::None);
        assert_eq!(v.bar, Some(Bar::Unsaved));
        assert_eq!(v.key(0xff0d, false, false, RECT), Request::Close);
        assert_eq!(fs::read(&path).unwrap(), b"Xone\r\ntwo\r\n");
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o750);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);

        File::options().write(true).open(&path).unwrap().set_modified(SystemTime::UNIX_EPOCH).unwrap();
        keys(&mut v, "Y");
        v.bar = None;
        keys(&mut v, "Y");
        v.save();
        assert!(v.dirty);
        v.save();
        assert!(!v.dirty);

        fs::write(&path, b"ok \xff").unwrap();
        assert!(!TextView::open(&path).editable);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn tabs_and_control_characters_have_drawn_columns() {
        let (shown, at) = expand("a\tb\u{1}");
        assert_eq!((shown.len(), at), (6, vec![0, 1, 4, 5, 6]));
    }
}
