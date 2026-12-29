//! Physical RandR outputs. Always resolve a UI selection against a fresh snapshot.
use crate::{model::DisplayMode, procutil::bounded_output};
use std::collections::HashMap;
use std::sync::Arc;
use std::fs;
use std::io::Write;
use std::process::Command;
use std::time::Duration;
#[cfg(test)]
use std::time::Instant;
use x11rb::connection::Connection;
use x11rb::protocol::randr;
use x11rb::rust_connection::RustConnection;
use x11rb::x11_utils::{Serialize, TryParse};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Layout {
    Extend,
    Mirror,
}

type Size = (u16, u16);
type Point = (u16, u16);

#[derive(Clone, Debug, PartialEq, Eq)]
struct View {
    id: u32,
    pos: Point,
    size: Size,
    // xrandr keeps rotation/reflection when only --mode and --pos are set.
    orientation: String,
}

// A RandR mode's name and XID are metadata. Every other ModeInfo field
// describes the signal, including polarity, interlace and double-scan flags.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Timing {
    dot_clock: u32,
    horizontal: [u16; 5], // display, sync start, sync end, total, skew
    vertical: [u16; 4],   // display, sync start, sync end, total
    flags: u32,
}

impl Timing {
    fn from_protocol(mode: &randr::ModeInfo) -> Option<Self> {
        let horizontal = [mode.width, mode.hsync_start, mode.hsync_end, mode.htotal, mode.hskew];
        let vertical = [mode.height, mode.vsync_start, mode.vsync_end, mode.vtotal];
        // Virtual outputs may have no timing information. A shared live XID
        // still identifies their mode, but two unknown timings cannot match.
        if mode.dot_clock == 0 || mode.width == 0 || mode.height == 0
            || !horizontal[..4].is_sorted() || !vertical.is_sorted() {
            return None;
        }
        Some(Self {
            dot_clock: mode.dot_clock, horizontal, vertical, flags: mode.mode_flags.into(),
        })
    }
}

type Timings = HashMap<u32, Timing>;

#[derive(Clone)]
pub(crate) struct Output {
    pub name: String,
    pub primary: bool,
    pub modes: Vec<DisplayMode>,
    pub brightness: Option<u8>,
    timings: Arc<Timings>,
    view: Option<View>,
    connected: bool,
    complex_geometry: bool,
}

#[derive(Clone)]
struct Snapshot {
    outputs: Vec<Output>,
    frame: Size,
    min: Size,
    max: Size,
}

fn screen_size(text: &str, field: &str) -> Option<Size> {
    let mut words = text.split_once(field)?.1.split_whitespace();
    let w = words.next()?.parse().ok()?;
    (words.next()? == "x").then_some(())?;
    Some((w, words.next()?.trim_end_matches(',').parse().ok()?))
}

fn xid(text: &str) -> Option<u32> {
    u32::from_str_radix(text.strip_prefix("(0x")?.strip_suffix(')')?, 16).ok()
}

// RandR CRTC coordinates in an xrandr screen are non-negative.
fn geometry(text: &str) -> Option<(Size, Point)> {
    let (w, rest) = text.split_once('x')?;
    let mut parts = rest.split('+');
    let h = parts.next()?.parse().ok()?;
    let x = parts.next()?.parse().ok()?;
    let y = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(((w.parse().ok()?, h), (x, y)))
}

fn output_header(line: &str) -> Result<Option<Output>, String> {
    let words: Vec<_> = line.split_whitespace().collect();
    let connected = match words.get(1) {
        Some(&"connected") => true,
        Some(&"disconnected") => false,
        Some(&"unknown") if words.get(2) == Some(&"connection") => false,
        _ => return Ok(None),
    };
    let mut index = if words.get(1) == Some(&"unknown") { 3 } else { 2 };
    let primary = words.get(index) == Some(&"primary");
    index += usize::from(primary);
    let word = words.get(index).copied().unwrap_or("");
    let view = if word.starts_with('(') || word.is_empty() {
        None
    } else {
        let (size, pos) = geometry(word)
            .ok_or_else(|| format!("Cannot read the position of {}", words[0]))?;
        let id = words.get(index + 1).and_then(|s| xid(s))
            .ok_or_else(|| format!("Cannot read the active mode of {}", words[0]))?;
        let orientation = words[index + 2..].iter().take_while(|w| !w.starts_with('('))
            .copied().collect::<Vec<_>>().join(" ");
        Some(View { id, pos, size, orientation })
    };
    Ok(Some(Output {
        name: words[0].to_owned(), connected, primary, view, modes: Vec::new(),
        brightness: None, complex_geometry: false, timings: Arc::default(),
    }))
}

fn value_after<'a>(line: &'a str, token: &str) -> Option<&'a str> {
    let mut words = line.split_whitespace();
    words.find(|w| *w == token)?;
    words.next()
}

fn parse(text: &str) -> Result<Snapshot, String> {
    let mut lines = text.lines();
    let header = lines.next().unwrap_or("");
    let fail = || "Cannot read the RandR framebuffer limits".to_owned();
    let mut state = Snapshot {
        frame: screen_size(header, "current").ok_or_else(fail)?,
        min: screen_size(header, "minimum").ok_or_else(fail)?,
        max: screen_size(header, "maximum").ok_or_else(fail)?,
        outputs: Vec::new(),
    };
    let mut timing: Option<u32> = None;
    let mut width: Option<u16> = None;
    while let Some(line) = lines.next() {
        if line.is_empty() {
            continue;
        }
        if !line.starts_with(char::is_whitespace) {
            if let Some(output) = output_header(line)? {
                state.outputs.push(output);
            }
            timing = None;
            continue;
        }
        let Some(out) = state.outputs.last_mut() else { continue };
        let line = line.trim();
        if let Some(value) = line.strip_prefix("Brightness:") {
            out.brightness = value.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.)
                .map(|v| (v * 100.).round().clamp(0., 100.) as u8);
        } else if let Some(row) = line.strip_prefix("Transform:") {
            let rows = [row, lines.next().unwrap_or(""), lines.next().unwrap_or("")];
            let values: Vec<_> = rows.iter().flat_map(|row| row.split_whitespace())
                .map(str::parse::<f64>).collect::<Result<_, _>>()
                .map_err(|_| format!("Cannot read the transform of {}", out.name))?;
            out.complex_geometry |= values.as_slice() != [1., 0., 0., 0., 1., 0., 0., 0., 1.];
        } else if let Some(pan) = line.strip_prefix("Panning:") {
            out.complex_geometry |= !pan.trim().starts_with("0x0+0+0");
        } else if line.starts_with("h:") {
            width = value_after(line, "width").and_then(|v| v.parse().ok());
        } else if line.starts_with("v:") {
            if let Some(id) = timing.take() {
                let height = value_after(line, "height").and_then(|v| v.parse::<u16>().ok());
                let rate = value_after(line, "clock").and_then(|s| s.strip_suffix("Hz"))
                    .and_then(|v| v.parse::<f32>().ok()).filter(|r| r.is_finite() && *r > 0.0);
                let (Some(w), Some(h)) = (width.take(), height) else {
                    return Err(format!("Cannot read a mode of {}", out.name));
                };
                if !out.modes.iter().any(|m| m.randr_id == id) {
                    out.modes.push(DisplayMode {
                        randr_id: id, output: Some(out.name.clone()), width: w, height: h, refresh: rate,
                        current: out.view.as_ref().is_some_and(|v| v.id == id),
                    });
                }
            }
        } else if let Some(id) = line.split_whitespace().find_map(xid) {
            // A mode record has a pixel clock immediately after its ID. Names can
            // contain spaces and need not encode the physical resolution.
            if line.split_whitespace().any(|w| w.ends_with("MHz")) {
                timing = Some(id);
                width = None;
            }
        }
    }
    for o in &state.outputs {
        if o.connected && o.view.as_ref().is_some_and(|v| !o.modes.iter().any(|m| m.randr_id == v.id)) {
            return Err(format!("RandR did not report the active timing for {}", o.name));
        }
    }
    Ok(state)
}

fn xrandr(display: &str, args: &[String]) -> Result<String, String> {
    let mut command = Command::new("xrandr");
    command.env("DISPLAY", display).env("LC_ALL", "C").args(args);
    let result = bounded_output(&mut command, "xrandr", Duration::from_secs(4))?;
    let status = result.status;
    let stdout = String::from_utf8_lossy(&result.stdout);
    let stderr = String::from_utf8_lossy(&result.stderr);
    let error = stderr.lines().chain(stdout.lines()).find(|line| {
        let l = line.to_ascii_lowercase();
        (l.contains("failed") && !l.contains("failed to get size of gamma"))
            || l.starts_with("x error") || l.starts_with("cannot find")
            || l.starts_with("xrandr: cannot")
    });
    if !status.success() || error.is_some() {
        let detail = error.or_else(|| stderr.lines().next()).unwrap_or("command failed");
        return Err(format!("xrandr ({status}): {detail}"));
    }
    Ok(stdout.into_owned())
}

fn has_usable_output(state: &Snapshot) -> bool {
    state.outputs.iter().any(|o| o.connected && !o.modes.is_empty())
}

fn snapshot(display: &str) -> Result<Snapshot, String> {
    // A plain query makes the server probe every connector over DDC, which can
    // freeze the whole screen for seconds on real monitors. The server already
    // knows its outputs; probe only when it reports none that can be used.
    let known = xrandr(display, &["--current".into(), "--verbose".into()]).and_then(|text| parse(&text));
    if known.as_ref().is_ok_and(has_usable_output) {
        return known;
    }
    parse(&xrandr(display, &["--query".into(), "--verbose".into()])?)
}

pub(crate) const TIMING_PROBE: &str = "--internal-randr-mode-info";

// Internal child protocol: a sequence of standard fixed-width RandR ModeInfo
// wire records. GetScreenResourcesCurrent limits the record count to u16.
pub(crate) fn write_protocol_modes() -> crate::AnyResult<()> {
    let (conn, screen) = RustConnection::connect(None)?;
    let root = conn.setup().roots[screen].root;
    let resources = randr::get_screen_resources_current(&conn, root)?.reply()?;
    let mut stdout = std::io::stdout().lock();
    for mode in &resources.modes {
        stdout.write_all(&mode.serialize())?;
    }
    Ok(())
}

fn decode_timings(mut bytes: &[u8]) -> Option<Timings> {
    let mut timings = HashMap::new();
    while !bytes.is_empty() {
        let (mode, rest) = randr::ModeInfo::try_parse(bytes).ok()?;
        if let Some(timing) = Timing::from_protocol(&mode) {
            timings.insert(mode.id, timing);
        }
        bytes = rest;
    }
    Some(timings)
}

fn detailed_snapshot(display: &str) -> Result<Snapshot, String> {
    let mut state = snapshot(display)?;
    if state.outputs.iter().filter(|o| o.connected && !o.modes.is_empty()).take(2).count() < 2 {
        return Ok(state);
    }
    // Isolate the native X handshake and reply in a child that can be killed
    // and reaped even when the driver or X server stops responding.
    let mut probe = Command::new("/proc/self/exe");
    probe.arg(TIMING_PROBE).env("DISPLAY", display);
    let result = bounded_output(&mut probe, "RandR timing probe", Duration::from_secs(2));
    if let Some(timings) = result.ok().filter(|r| r.status.success())
        .and_then(|r| decode_timings(&r.stdout)) {
        let timings = Arc::new(timings);
        for out in &mut state.outputs {
            out.timings = Arc::clone(&timings);
        }
    }
    Ok(state)
}

pub(crate) fn query(display: &str) -> Result<Vec<Output>, String> {
    Ok(detailed_snapshot(display)?.outputs.into_iter().filter(|o| o.connected).collect())
}

fn internal(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    ["edp", "lvds", "dsi", "lcd"].iter().any(|prefix| n.starts_with(prefix))
}

pub(crate) fn main_output(outputs: &[Output]) -> Option<&Output> {
    outputs.iter().filter(|o| o.connected).min_by_key(|o| (
        o.view.is_none(), !internal(&o.name), !o.primary,
    ))
}

fn overlaps(a: &View, b: &View) -> bool {
    let ends = |p: u16, n: u16| u32::from(p) + u32::from(n);
    u32::from(a.pos.0) < ends(b.pos.0, b.size.0) && u32::from(b.pos.0) < ends(a.pos.0, a.size.0)
        && u32::from(a.pos.1) < ends(b.pos.1, b.size.1) && u32::from(b.pos.1) < ends(a.pos.1, a.size.1)
}

pub(crate) fn layout(outputs: &[Output], name: &str) -> Option<Layout> {
    let main = main_output(outputs)?;
    if main.name == name { return None }
    let a = main.view.as_ref()?;
    let b = outputs.iter().find(|o| o.connected && o.name == name)?.view.as_ref()?;
    if a.pos == b.pos && a.size == b.size {
        Some(Layout::Mirror)
    } else if !overlaps(a, b) {
        Some(Layout::Extend)
    } else {
        None // A custom partially overlapping arrangement.
    }
}

fn mirror_mode_id(out: &Output, selected: &DisplayMode) -> Option<u32> {
    let exact = out.timings.get(&selected.randr_id);
    out.modes.iter().filter(|m| {
        if (m.width, m.height) != (selected.width, selected.height) {
            return false;
        }
        m.randr_id == selected.randr_id || exact.is_some_and(|timing| {
            timing.horizontal[0] == selected.width && timing.vertical[0] == selected.height
                && out.timings.get(&m.randr_id) == Some(timing)
        })
    }).min_by_key(|m| (m.randr_id != selected.randr_id, !m.current)).map(|m| m.randr_id)
}

pub(crate) fn can_mirror(main: &Output, external_mode: &DisplayMode) -> bool {
    mirror_mode_id(main, external_mode).is_some()
}

fn mode_id(o: &Output, selected: &DisplayMode) -> Option<u32> {
    if selected.output.as_deref() != Some(o.name.as_str()) {
        return mirror_mode_id(o, selected);
    }
    o.modes.iter().find(|m| m.randr_id == selected.randr_id && m.width == selected.width
        && m.height == selected.height && m.refresh == selected.refresh).map(|m| m.randr_id)
}

fn set_mode(out: &mut Output, mode: &DisplayMode) -> Result<(), String> {
    let id = mode_id(out, mode).ok_or_else(|| format!("{} does not support {}", out.name, mode.label()))?;
    let v = out.view.get_or_insert_with(|| View {
        id, pos: (0, 0), size: (0, 0), orientation: "normal".to_owned(),
    });
    v.id = id;
    v.size = if v.orientation.split_whitespace().any(|w| matches!(w, "left" | "right")) {
        (mode.height, mode.width)
    } else {
        (mode.width, mode.height)
    };
    Ok(())
}

fn bounds(outputs: &[Output], min: Size) -> Result<Size, String> {
    let mut size = min;
    for v in outputs.iter().filter_map(|o| o.view.as_ref()) {
        let end = |p: u16, n: u16| p.checked_add(n).ok_or("Display layout exceeds the RandR coordinate range");
        size.0 = size.0.max(end(v.pos.0, v.size.0)?);
        size.1 = size.1.max(end(v.pos.1, v.size.1)?);
    }
    Ok(size)
}

fn plan(before: &Snapshot, name: &str, mode: &DisplayMode, requested: Option<Layout>, guard: bool)
    -> Result<Snapshot, String>
{
    let mut next = before.clone();
    let dst = next.outputs.iter().position(|o| o.connected && o.name == name)
        .ok_or_else(|| format!("{name} is no longer connected"))?;
    if mode.output.as_deref() != Some(name) { return Err("The selected mode belongs to another output".into()) }
    if before.outputs.iter().any(|o| o.view.is_some() && (!o.connected || o.complex_geometry)) {
        return Err("An active output uses panning, a custom transform, or a disconnected connector. Adjust it in xrandr first.".into());
    }
    let main = main_output(&before.outputs).ok_or("No connected display")?;
    let base = before.outputs.iter().position(|o| o.name == main.name).unwrap();
    let target_layout = match requested {
        Some(_) if dst == base || main.view.is_none() => return Err("Choose an external display with an active main display".into()),
        Some(l) => Some(l),
        None if dst == base => None,
        None => layout(&before.outputs, name).or(Some(Layout::Extend)),
    };
    set_mode(&mut next.outputs[dst], mode)?;
    if target_layout == Some(Layout::Mirror) || dst == base {
        // Retain any other monitors already mirroring the main display.
        let mirror_group: Vec<_> = before.outputs.iter().enumerate()
            .filter(|(i, o)| (*i == dst && dst != base) || layout(&before.outputs, &o.name) == Some(Layout::Mirror))
            .map(|(i, _)| i).collect();
        if !mirror_group.is_empty() {
            let common_error = || format!("No common {} mode with verified signal timings and orientation. Refresh the displays or choose another mode.", mode.label());
            set_mode(&mut next.outputs[base], mode).map_err(|_| common_error())?;
            let main_view = next.outputs[base].view.clone().unwrap();
            for i in mirror_group {
                set_mode(&mut next.outputs[i], mode).map_err(|_| common_error())?;
                let v = next.outputs[i].view.as_mut().unwrap();
                if v.size != main_view.size { return Err(common_error()) }
                v.pos = main_view.pos;
            }
        }
    } else if target_layout == Some(Layout::Extend) {
        let others = || next.outputs.iter().enumerate().filter(|(i, _)| *i != dst).filter_map(|(_, o)| o.view.as_ref());
        let v = next.outputs[dst].view.as_ref().unwrap();
        if before.outputs[dst].view.is_none() || others().any(|other| overlaps(v, other)) {
            let mut right = 0;
            for o in others() {
                right = right.max(o.pos.0.checked_add(o.size.0).ok_or("Display layout is too wide")?);
            }
            let top = main.view.as_ref().map_or(0, |v| v.pos.1);
            next.outputs[dst].view.as_mut().unwrap().pos = (right, top);
        }
    }
    let old = bounds(&before.outputs, before.min)?;
    let needed = bounds(&next.outputs, before.min)?;
    // Preserve explicitly reserved desktop space. Frozen framebuffers can host
    // smaller modes or clones without asking the driver to reallocate.
    let axis = |prior: u16, used: u16, wanted: u16| if guard || prior > used { wanted.max(prior) } else { wanted };
    next.frame = (axis(before.frame.0, old.0, needed.0), axis(before.frame.1, old.1, needed.1));
    if guard && next.frame != before.frame {
        return Err(format!("This iPad display driver crashes when resizing its {}x{} framebuffer. Select Mirror or a mode that fits.", before.frame.0, before.frame.1));
    }
    if next.frame.0 > before.max.0 || next.frame.1 > before.max.1 {
        return Err(format!("Layout needs {}x{} but RandR allows at most {}x{}", next.frame.0, next.frame.1, before.max.0, before.max.1));
    }
    Ok(next)
}

fn guarded_driver() -> bool {
    let ipad = ["/proc/device-tree/model", "/sys/firmware/devicetree/base/model"].iter()
        .filter_map(|p| fs::read_to_string(p).ok()).any(|m| m.trim_end_matches('\0') == "Apple iPad 6 (Wi-Fi)");
    if ipad { return true; }
    fs::read_dir("/sys/class/drm").into_iter().flatten().flatten()
        .filter_map(|e| fs::read_link(e.path().join("device/driver")).ok())
        .filter_map(|path| path.file_name().map(|v| v.to_string_lossy().to_ascii_lowercase()))
        .any(|driver| driver == "apple-adbe")
}

fn configuration_args(frame: Size, changes: &[&Output]) -> Vec<String> {
    let mut args = vec!["--fb".into(), format!("{}x{}", frame.0, frame.1)];
    for out in changes {
        args.extend(["--output".into(), out.name.clone()]);
        if let Some(v) = &out.view {
            args.extend(["--mode".into(), format!("0x{:x}", v.id), "--pos".into(), format!("{}x{}", v.pos.0, v.pos.1)]);
        } else {
            args.push("--off".into());
        }
    }
    args
}

fn matches(expected: &Snapshot, actual: &Snapshot) -> bool {
    expected.frame == actual.frame && expected.outputs.iter().filter(|o| o.connected || o.view.is_some())
        .all(|o| actual.outputs.iter().any(|a| a.name == o.name && a.connected == o.connected && a.view == o.view))
        && actual.outputs.iter().filter(|o| o.view.is_some()).all(|o| expected.outputs.iter().any(|e| o.name == e.name))
}

fn run_transaction(
    before: &Snapshot, planned: &Snapshot, frozen_frame: bool,
    mut run: impl FnMut(&[String]) -> Result<(), String>,
    mut read: impl FnMut() -> Result<Snapshot, String>,
) -> Result<(), String> {
    let changes: Vec<_> = planned.outputs.iter().zip(&before.outputs)
        .filter(|(new, old)| new.view != old.view).map(|(new, _)| new).collect();
    if changes.is_empty() && planned.frame == before.frame { return Ok(()) }
    let args = configuration_args(planned.frame, &changes);
    let mut dry = vec!["--dryrun".to_owned()];
    dry.extend_from_slice(&args);
    run(&dry)?;
    // Recheck after the dry-run, before writing any state (hotplug, rotation,
    // or a second display settings client may have raced our initial query).
    if !matches(before, &read()?) {
        return Err("Display configuration changed. Refresh and try again.".into());
    }
    let result = run(&args);
    let observed = read();
    if result.is_ok() && observed.as_ref().is_ok_and(|s| matches(planned, s)) { return Ok(()) }
    let cause = result.err().or_else(|| observed.as_ref().err().cloned())
        .unwrap_or_else(|| "RandR did not apply the requested configuration".to_owned());
    if observed.as_ref().is_ok_and(|s| matches(before, s)) { return Err(cause) }
    // Restore only the affected connectors. If a connector vanished, or a new
    // monitor became active, do not turn off the last remaining live display.
    let mut restore = Vec::new();
    let mut restore_frame = before.frame;
    if let Ok(now) = &observed {
        // xrandr can disable *other* CRTCs while reallocating the screen.
        // Recover every previously active monitor whose actual state differs.
        for old in before.outputs.iter().filter(|o| o.connected) {
            if let Some(o) = now.outputs.iter().find(|o| o.connected && o.name == old.name) {
                let touched = changes.iter().any(|c| c.name == old.name);
                let can_restore = old.view.as_ref().is_none_or(|v| o.modes.iter().any(|m| m.randr_id == v.id));
                if can_restore && (old.view.is_some() || (touched && o.view != old.view)) {
                    restore.push(old);
                }
            }
        }
        let mut after_restore = now.clone();
        for old in &restore {
            if let Some(o) = after_restore.outputs.iter_mut().find(|o| o.name == old.name) {
                o.view = old.view.clone();
            }
        }
        if !after_restore.outputs.iter().any(|o| o.connected && o.view.is_some()) {
            return Err(format!("{cause}. Connect the original display to restore the previous layout."));
        }
        restore_frame = bounds(&after_restore.outputs, before.frame)?;
        if frozen_frame {
            let needed = bounds(&after_restore.outputs, now.min)?;
            if needed.0 > now.frame.0 || needed.1 > now.frame.1 {
                return Err(format!("{cause}. Restoring the original layout would resize this driver's framebuffer."));
            }
            restore_frame = now.frame;
        }
    } else if frozen_frame {
        return Err(format!("{cause}. Cannot verify a safe framebuffer size for recovery."));
    } else {
        // The originating display server cannot be inspected. A best-effort
        // restoration may re-enable old outputs but must never turn one off.
        restore.extend(before.outputs.iter().filter(|o| o.connected && o.view.is_some()));
    }
    if restore.is_empty() { return Err(format!("{cause}. The original outputs are unavailable.")) }
    let undo = configuration_args(restore_frame, &restore);
    let rolled_back = run(&undo);
    let restored = read();
    if restored.as_ref().is_ok_and(|s| matches(before, s)) {
        Err(format!("{cause}. Previous configuration restored."))
    } else {
        let detail = rolled_back.err().or_else(|| restored.err())
            .unwrap_or_else(|| "the connected outputs or their settings changed".to_owned());
        Err(format!("{cause}. Could not confirm full restoration: {detail}"))
    }
}

pub(crate) fn apply(display: &str, name: &str, mode: &DisplayMode, layout: Option<Layout>) -> Result<(), String> {
    let before = detailed_snapshot(display)?;
    let frozen_frame = guarded_driver();
    let plan = plan(&before, name, mode, layout, frozen_frame)?;
    run_transaction(&before, &plan, frozen_frame, |args| xrandr(display, args).map(drop), || snapshot(display))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Physical iPad 6, :0. Relevant lines from xrandr --query --verbose.
    const IPAD: &str = "\
Screen 0: minimum 320 x 200, current 1536 x 2048, maximum 4096 x 4096
eDP-1 connected primary 1536x2048+0+0 (0x41) normal (normal left inverted right x axis y axis) 0mm x 0mm
    Transform:  1.000000 0.000000 0.000000
                0.000000 1.000000 0.000000
                0.000000 0.000000 1.000000
  1536x2048 (0x41) 188.743MHz *current +preferred
        h: width  1536 start 1536 end 1536 total 1536 skew    0 clock 122.88KHz
        v: height 2048 start 2048 end 2048 total 2048           clock  60.00Hz
";
    #[test]
    fn probes_connectors_only_without_a_usable_output() {
        assert!(has_usable_output(&parse(IPAD).unwrap()));
        let unplugged = "Screen 0: minimum 320 x 200, current 320 x 200, maximum 4096 x 4096\n\
HDMI-1 disconnected (normal left inverted right x axis y axis)\n";
        assert!(!parse(unplugged).is_ok_and(|state| has_usable_output(&state)));
    }

    // A disabled external monitor with custom names and distinct rates.
    const EXTERNAL: &str = "\
HDMI-1 connected (normal left inverted right x axis y axis)
  Panel native (0x41) 188.743MHz +preferred
        h: width 1536 start 1536 end 1536 total 1536 skew 0 clock 122.88KHz
        v: height 2048 start 2048 end 2048 total 2048 clock 60.00Hz
  Panel film (0x52) 188.554MHz
        h: width 1536 start 1536 end 1536 total 1536 skew 0 clock 122.76KHz
        v: height 2048 start 2048 end 2048 total 2048 clock 59.94Hz
DP-2 disconnected (normal left inverted right x axis y axis)
";
    fn fixture() -> Snapshot {
        parse(&format!("{IPAD}{EXTERNAL}")).unwrap()
    }

    #[test]
    fn reads_physical_connectors_timings_and_orientation() {
        let state = fixture();
        let panel = main_output(&state.outputs).unwrap();
        assert_eq!(panel.name, "eDP-1");
        assert_eq!(panel.view.as_ref().unwrap().size, (1536, 2048));
        assert!(panel.modes[0].current);
        let ext = &state.outputs[1];
        assert!(ext.connected && ext.view.is_none());
        assert_eq!(ext.modes.len(), 2);
        assert_eq!(ext.modes[1].randr_id, 0x52);
        assert_eq!(ext.modes[1].refresh, Some(59.94));
        assert!(!ext.modes[1].current);
        assert!(!state.outputs[2].connected);
        assert!(state.outputs[2].modes.is_empty());

        let rotated = IPAD.replace("1536 x 2048,", "2048 x 1536,")
            .replace("1536x2048+0+0 (0x41) normal", "2048x1536+0+0 (0x41) left");
        let rotated = parse(&rotated).unwrap();
        let mode = &rotated.outputs[0].modes[0];
        assert_eq!((mode.width, mode.height), (1536, 2048));
        let plan = plan(&rotated, "eDP-1", mode, None, true).unwrap();
        assert_eq!(plan.outputs[0].view, rotated.outputs[0].view);
    }

    #[test]
    fn extend_keeps_panel_and_uses_exact_external_timing() {
        let state = fixture();
        let ext = &state.outputs[1];
        let plan = plan(&state, &ext.name, &ext.modes[1], Some(Layout::Extend), false).unwrap();
        assert_eq!(plan.outputs[0].view, state.outputs[0].view);
        assert_eq!(plan.frame, (3072, 2048));
        assert_eq!(layout(&plan.outputs, &ext.name), Some(Layout::Extend));
        assert_eq!(configuration_args(plan.frame, &[&plan.outputs[1]]),
            ["--fb", "3072x2048", "--output", "HDMI-1", "--mode", "0x52", "--pos", "1536x0"]);
    }

    #[test]
    fn mirror_requires_common_mode_and_fits_guarded_frame() {
        let state = fixture();
        let ext = &state.outputs[1];
        let panel = &state.outputs[0];
        assert!(!can_mirror(panel, &ext.modes[1]));
        assert!(plan(&state, &ext.name, &ext.modes[1], Some(Layout::Mirror), false)
            .err().unwrap().contains("No common"));
        assert!(plan(&state, &ext.name, &ext.modes[0], Some(Layout::Extend), true)
            .err().unwrap().contains("framebuffer"));
        let cloned = plan(&state, &ext.name, &ext.modes[0], Some(Layout::Mirror), true).unwrap();
        assert_eq!(layout(&cloned.outputs, &ext.name), Some(Layout::Mirror));
        assert_eq!(cloned.frame, state.frame);
        assert_eq!(cloned.outputs[0].view, panel.view);
    }

    fn sample_modeline(id: u32) -> randr::ModeInfo {
        randr::ModeInfo {
            id, width: 1536, height: 2048, dot_clock: 201_600_000,
            hsync_start: 1544, hsync_end: 1552, htotal: 1600, hskew: 0,
            vsync_start: 2050, vsync_end: 2055, vtotal: 2100, name_len: 0,
            mode_flags: 5u32.into(),
        }
    }

    fn mirror_pair(external: randr::ModeInfo) -> Snapshot {
        let panel = sample_modeline(0x41);
        let mut state = fixture();
        state.outputs[1].modes[0].randr_id = external.id;
        // Exercise the child-to-parent wire format as well as planning. Both
        // synthetic connectors print 1536x2048 60.00Hz in the selection list.
        let mut wire = Vec::new();
        wire.extend_from_slice(&panel.serialize());
        wire.extend_from_slice(&external.serialize());
        let timings = Arc::new(decode_timings(&wire).unwrap());
        for out in &mut state.outputs {
            out.timings = Arc::clone(&timings);
        }
        state
    }

    #[test]
    fn mirror_matches_identical_protocol_timings_across_distinct_ids() {
        let mut external = sample_modeline(0x51);
        external.name_len = 9; // Names are not part of the signal.
        let state = mirror_pair(external);
        let mode = &state.outputs[1].modes[0];
        assert!(can_mirror(&state.outputs[0], mode));
        let mirrored = plan(&state, "HDMI-1", mode, Some(Layout::Mirror), false).unwrap();
        assert_eq!(mirrored.outputs[0].view.as_ref().unwrap().id, 0x41);
        assert_eq!(mirrored.outputs[1].view.as_ref().unwrap().id, 0x51);
        assert_eq!(layout(&mirrored.outputs, "HDMI-1"), Some(Layout::Mirror));
    }

    #[test]
    fn equal_rounded_refresh_cannot_mask_a_different_signal() {
        let full = sample_modeline(0x51);
        for different in [
            randr::ModeInfo { dot_clock: full.dot_clock + 1, ..full },
            randr::ModeInfo { hsync_start: full.hsync_start + 1, ..full },
            randr::ModeInfo { hsync_end: full.hsync_end + 1, ..full },
            randr::ModeInfo { vsync_start: full.vsync_start + 1, ..full },
            randr::ModeInfo { vsync_end: full.vsync_end + 1, ..full },
            randr::ModeInfo { hskew: 1, ..full },
            randr::ModeInfo { mode_flags: 6u32.into(), ..full },
            randr::ModeInfo { dot_clock: 0, ..full },
        ] {
            let state = mirror_pair(different);
            let main = &state.outputs[0];
            let mode = &state.outputs[1].modes[0];
            assert_eq!(main.modes[0].refresh, mode.refresh);
            assert!(!can_mirror(main, mode));
            assert!(plan(&state, "HDMI-1", mode, Some(Layout::Mirror), false).is_err());
        }
    }

    #[test]
    fn unknown_timings_only_allow_a_shared_live_mode_id() {
        let mut state = fixture(); // No protocol timing table.
        state.outputs[0].modes[0].refresh = None;
        state.outputs[1].modes[0].refresh = None;
        assert!(can_mirror(&state.outputs[0], &state.outputs[1].modes[0]));
        assert!(plan(&state, "HDMI-1", &state.outputs[1].modes[0], Some(Layout::Mirror), false).is_ok());
        state.outputs[1].modes[0].randr_id = 0x51;
        assert!(!can_mirror(&state.outputs[0], &state.outputs[1].modes[0]));
        assert!(plan(&state, "HDMI-1", &state.outputs[1].modes[0], Some(Layout::Mirror), false).is_err());
    }

    #[test]
    fn blocked_probe_times_out_and_reaps_its_child() {
        let mut sleep = Command::new("sleep");
        sleep.arg("5");
        let start = Instant::now();
        let err = bounded_output(&mut sleep, "test timing probe", Duration::from_millis(35)).unwrap_err();
        assert!(err.contains("timed out"));
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn stale_selection_cannot_change_a_reconnected_monitor() {
        let state = fixture();
        let mode = &state.outputs[1].modes[0];
        let mut hotplug = state.clone();
        hotplug.outputs[1].connected = false;
        assert!(plan(&hotplug, "HDMI-1", mode, None, false).err().unwrap().contains("connected"));
        hotplug.outputs[1].connected = true;
        hotplug.outputs[1].modes[0].randr_id = 0x85;
        assert!(plan(&hotplug, "HDMI-1", mode, None, false).is_err());
        let current = plan(&state, "HDMI-1", mode, None, false).unwrap();
        let mut calls = Vec::new();
        let result = run_transaction(&state, &current, false, |args| {
            calls.push(args.to_vec());
            Ok(())
        }, || { hotplug.outputs[1].connected = false; Ok(hotplug.clone()) });
        assert!(result.unwrap_err().contains("changed"));
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0][0], "--dryrun");
    }

    #[test]
    fn false_success_after_partial_apply_restores_timing_panel_and_disabled_output() {
        let before = fixture();
        let planned = plan(&before, "HDMI-1", &before.outputs[1].modes[1], Some(Layout::Extend), false).unwrap();
        let mut broken = planned.clone();
        // Simulate xrandr exiting 0 after its CRTC reallocation blanked the panel.
        broken.outputs[0].view = None;
        let mut states = [before.clone(), broken, before.clone()].into_iter();
        let mut writes = Vec::new();
        let error = run_transaction(&before, &planned, false, |args| {
            writes.push(args.to_vec());
            Ok(())
        }, || Ok(states.next().unwrap())).unwrap_err();
        assert!(error.contains("Previous configuration restored"));
        assert_eq!(writes.len(), 3);
        assert_eq!(writes[0][0], "--dryrun");
        assert_eq!(writes[2], ["--fb", "1536x2048", "--output", "eDP-1", "--mode", "0x41",
            "--pos", "0x0", "--output", "HDMI-1", "--off"]);
    }
}
