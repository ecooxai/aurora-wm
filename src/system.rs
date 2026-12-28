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
use crate::textutil::*;
use crate::procutil::*;
use crate::files::*;

pub(crate) fn apply_xrandr_brightness(
    display: &str,
    output: Option<&str>,
    brightness_percent: u8,
) -> Result<(), String> {
    let brightness = f32::from(brightness_percent.clamp(10, 100)) / 100.0;
    if let Some(output) = output {
        let mut cmd = Command::new("xrandr");
        cmd.env("DISPLAY", display).args([
            "--output",
            output,
            "--brightness",
            &format!("{brightness:.2}"),
        ]);
        if control_output(&mut cmd).is_some_and(|o| o.status.success()) {
            return Ok(());
        }
        return Err(format!("Could not set brightness for {output}"));
    }

    Err("Could not find an active display output for brightness".to_string())
}

pub(crate) fn read_cpu_model() -> String {
    let soc = |key: &str| fs::read_to_string(Path::new("/sys/devices/soc0").join(key)).unwrap_or_default();
    fs::read_to_string("/proc/cpuinfo").ok()
        .and_then(|info| cpu_model_from(&info, &soc("family"), &soc("machine")))
        .unwrap_or_else(|| "Unknown CPU".to_string())
}

/// ARM reports numbers per core instead of a model name: the chip's name, when
/// the kernel has it, and its kinds of cores, the fastest first as they come last.
fn cpu_model_from(info: &str, family: &str, machine: &str) -> Option<String> {
    let values = |name: &'static str| info.lines().filter_map(move |line| {
        let (key, value) = line.split_once(':')?;
        (key.trim() == name).then(|| value.trim())
    });
    if let Some(model) = values("model name").next() {
        return Some(model.to_string());
    }
    let mut kinds: Vec<(String, usize)> = Vec::new();
    for (maker, part) in values("CPU implementer").zip(values("CPU part")) {
        let name = arm_core(maker, part);
        match kinds.iter_mut().find(|(known, _)| *known == name) {
            Some((_, count)) => *count += 1,
            None => kinds.push((name, 1)),
        }
    }
    let cores: Vec<String> = kinds.iter().rev().map(|(name, count)| {
        // Short enough for one row beside the chip's name
        let short = if kinds.len() > 1 { name.trim_start_matches("Cortex-") } else { name };
        format!("{count}× {short}")
    }).collect();
    let chip = format!("{} {}", family.trim(), machine.trim()).trim().to_string();
    match (chip.is_empty(), cores.is_empty()) {
        (true, true) => None,
        (false, true) => Some(chip),
        (true, false) => Some(cores.join(" + ")),
        (false, false) => Some(format!("{chip} · {}", cores.join(" + "))),
    }
}

fn arm_core(maker: &str, part: &str) -> String {
    let name = match (maker, part) {
        ("0x41", "0xd03") => "Cortex-A53",
        ("0x41", "0xd04") => "Cortex-A35",
        ("0x41", "0xd05") => "Cortex-A55",
        ("0x41", "0xd07") => "Cortex-A57",
        ("0x41", "0xd08") => "Cortex-A72",
        ("0x41", "0xd09") => "Cortex-A73",
        ("0x41", "0xd0a") => "Cortex-A75",
        ("0x41", "0xd0b") => "Cortex-A76",
        ("0x41", "0xd0c") => "Neoverse-N1",
        ("0x41", "0xd0d") => "Cortex-A77",
        ("0x41", "0xd40") => "Neoverse-V1",
        ("0x41", "0xd41") => "Cortex-A78",
        ("0x41", "0xd44") => "Cortex-X1",
        ("0x41", "0xd46") => "Cortex-A510",
        ("0x41", "0xd47") => "Cortex-A710",
        ("0x41", "0xd48") => "Cortex-X2",
        ("0x41", "0xd49") => "Neoverse-N2",
        ("0x41", "0xd4b") => "Cortex-A78C",
        ("0x41", "0xd4d") => "Cortex-A715",
        ("0x41", "0xd4e") => "Cortex-X3",
        ("0x41", "0xd4f") => "Neoverse-V2",
        ("0x41", "0xd80") => "Cortex-A520",
        ("0x41", "0xd81") => "Cortex-A720",
        ("0x41", "0xd82") => "Cortex-X4",
        ("0x41", _) => return format!("ARM {part}"),
        ("0x51", _) => return format!("Qualcomm {part}"),
        ("0x61", _) => return format!("Apple {part}"),
        _ => return format!("ARM core {maker}:{part}"),
    };
    name.to_string()
}

/// Temperature of the hottest sensor of a kind, in °C. A phone has dozens of
/// sensors, so their kinds are read only once.
pub(crate) fn sensor_temp(prefixes: &[&str]) -> Option<f32> {
    static ZONES: std::sync::OnceLock<Vec<(String, PathBuf)>> = std::sync::OnceLock::new();
    ZONES.get_or_init(|| {
        fs::read_dir("/sys/class/thermal").into_iter().flatten().flatten().filter_map(|zone| {
            let kind = fs::read_to_string(zone.path().join("type")).ok()?;
            Some((kind.trim().to_string(), zone.path().join("temp")))
        }).collect()
    }).iter()
        .filter(|(kind, _)| prefixes.iter().any(|p| kind.starts_with(p)))
        .filter_map(|(_, temp)| fs::read_to_string(temp).ok()?.trim().parse::<f32>().ok())
        .map(|v| v / 1000.0)
        .filter(|v| (1.0..150.0).contains(v))
        .reduce(f32::max)
}

pub(crate) fn read_cpu_times() -> Option<CpuTimes> {
    let text = fs::read_to_string("/proc/stat").ok()?;
    let line = text.lines().next()?;
    let nums: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .filter_map(|p| p.parse().ok())
        .collect();
    if nums.len() < 5 {
        return None;
    }
    let idle = nums[3] + nums.get(4).copied().unwrap_or(0);
    let total = nums.iter().sum();
    Some(CpuTimes { idle, total })
}

pub(crate) fn read_cpu_status(cpu_usage: f32) -> String {
    let temp = sensor_temp(&["x86_pkg_temp", "cpu"])
        .or_else(|| {
            let text = fs::read_to_string("/sys/class/thermal/thermal_zone0/temp").ok()?;
            Some(text.trim().parse::<f32>().ok()? / 1000.0)
        })
        .map(|v| format!("{}%, {v:.0} C", cpu_usage.round()));
    temp.unwrap_or_else(|| format!("{}% load", cpu_usage.round()))
}

pub(crate) fn read_memory() -> (u64, u64, u64, u64) {
    let Ok(text) = fs::read_to_string("/proc/meminfo") else {
        return (0, 0, 0, 0);
    };
    let mut total = 0;
    let mut available = 0;
    let mut swap_total = 0;
    let mut swap_free = 0;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let key = parts.next().unwrap_or("");
        let value = parts
            .next()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        match key {
            "MemTotal:" => total = value,
            "MemAvailable:" => available = value,
            "SwapTotal:" => swap_total = value,
            "SwapFree:" => swap_free = value,
            _ => {}
        }
    }
    (
        total,
        total.saturating_sub(available),
        swap_total,
        swap_total.saturating_sub(swap_free),
    )
}

fn user_config_dir() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".config"))
}

/// Screen rotation choice (Settings > Display > Rotation), applied by
/// /usr/local/libexec/aurora-rotate (started from /etc/aurora/xinitrc).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RotationMode {
    /// Follow the accelerometer.
    Auto,
    /// Locked upright (0 degrees, "Off").
    Normal,
    /// Locked at 90 degrees (xrandr "left").
    Left,
    /// Locked at 180 degrees.
    Inverted,
    /// Locked at 270 degrees (xrandr "right").
    Right,
}

/// Selector order and labels.
pub(crate) const ROTATION_CHOICES: [(RotationMode, &str); 5] = [
    (RotationMode::Auto, "Auto"),
    (RotationMode::Normal, "Off"),
    (RotationMode::Left, "90°"),
    (RotationMode::Inverted, "180°"),
    (RotationMode::Right, "270°"),
];

impl RotationMode {
    /// The word stored in the mode file (also the xrandr rotation).
    pub(crate) fn key(self) -> &'static str {
        match self {
            RotationMode::Auto => "auto",
            RotationMode::Normal => "normal",
            RotationMode::Left => "left",
            RotationMode::Inverted => "inverted",
            RotationMode::Right => "right",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Some(match key.trim().to_ascii_lowercase().as_str() {
            "auto" => RotationMode::Auto,
            "normal" | "off" | "0" | "locked" => RotationMode::Normal,
            "left" | "90" => RotationMode::Left,
            "inverted" | "180" => RotationMode::Inverted,
            "right" | "270" => RotationMode::Right,
            _ => return None,
        })
    }
}

/// One word per user (auto/normal/left/inverted/right), read by aurora-rotate.
pub(crate) fn rotation_mode_path() -> PathBuf {
    user_config_dir().join("aurora-wm").join("rotation")
}

/// Pre-selector lock file (auto rotate off); still honoured when no mode
/// file exists, as "Off".
fn legacy_rotation_lock_path() -> PathBuf {
    user_config_dir().join("omarchy").join("rotation-lock")
}

pub(crate) fn rotation_mode() -> RotationMode {
    match fs::read_to_string(rotation_mode_path()) {
        Ok(text) => RotationMode::from_key(&text).unwrap_or(RotationMode::Auto),
        Err(_) if legacy_rotation_lock_path().exists() => RotationMode::Normal,
        Err(_) => RotationMode::Auto,
    }
}

pub(crate) fn set_rotation_mode(mode: RotationMode) -> Result<(), String> {
    let path = rotation_mode_path();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|err| format!("Rotation: {err}"))?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, format!("{}\n", mode.key()))
        .and_then(|()| fs::rename(&tmp, &path))
        .map_err(|err| format!("Rotation: {err}"))?;
    let _ = fs::remove_file(legacy_rotation_lock_path());
    wake_rotate_helper();
    Ok(())
}

/// Nudge aurora-rotate to re-read the mode now instead of at its next poll:
/// it sleeps reading this FIFO. Non-blocking; no reader (helper not
/// running) is not an error.
fn wake_rotate_helper() {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let dir = env::var_os("XDG_RUNTIME_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    let fifo = dir.join("aurora-rotate.wake");
    if let Ok(mut f) = fs::OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(&fifo)
    {
        let _ = f.write_all(b"\n");
    }
}

/// Whether an IIO accelerometer exists now. On some boots the AOP (motion
/// coprocessor) firmware crashes during init and there is none until reboot.
pub(crate) fn accelerometer_available() -> bool {
    fs::read_dir("/sys/bus/iio/devices")
        .map(|entries| {
            entries
                .flatten()
                .any(|e| e.path().join("in_accel_x_raw").exists())
        })
        .unwrap_or(false)
}

/// One active swap area from /proc/swaps; zram devices carry their
/// compressor and the RAM their compressed pages occupy.
#[derive(Clone, Default)]
pub(crate) struct SwapArea {
    pub(crate) path: String,
    pub(crate) zram: bool,
    pub(crate) size_kb: u64,
    pub(crate) used_kb: u64,
    pub(crate) zram_algorithm: Option<String>,
    pub(crate) zram_ram_kb: Option<u64>,
}

pub(crate) fn read_swaps() -> Vec<SwapArea> {
    let Ok(text) = fs::read_to_string("/proc/swaps") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in text.lines().skip(1) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 4 {
            continue;
        }
        // /proc/swaps escapes spaces in paths as \040.
        let path = fields[0].replace("\\040", " ");
        let size_kb = fields[2].parse().unwrap_or(0);
        let used_kb = fields[3].parse().unwrap_or(0);
        let zram_name = path
            .strip_prefix("/dev/")
            .filter(|name| name.starts_with("zram"))
            .map(str::to_string);
        let mut area = SwapArea { path, zram: zram_name.is_some(), size_kb, used_kb, ..Default::default() };
        if let Some(name) = zram_name {
            let sys = format!("/sys/block/{name}");
            // "lzo [lz4] zstd": the selected algorithm is bracketed.
            area.zram_algorithm = fs::read_to_string(format!("{sys}/comp_algorithm"))
                .ok()
                .and_then(|algos| {
                    algos
                        .split_whitespace()
                        .find_map(|a| a.strip_prefix('[').and_then(|a| a.strip_suffix(']')))
                        .map(str::to_string)
                });
            // mm_stat: orig_data_size compr_data_size mem_used_total ... (bytes)
            area.zram_ram_kb = fs::read_to_string(format!("{sys}/mm_stat"))
                .ok()
                .and_then(|stat| stat.split_whitespace().nth(2)?.parse::<u64>().ok())
                .map(|bytes| bytes / 1024);
        }
        out.push(area);
    }
    out
}

/// Compact size for swap rows: MB below 1 GB, otherwise GB.
pub(crate) fn format_swap_size(kib: u64) -> String {
    if kib < 1024 * 1024 {
        format!("{} MB", (kib + 512) / 1024)
    } else {
        format_gb(kib)
    }
}

pub(crate) fn read_gpus() -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir("/sys/class/drm") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("card") || name.contains('-') {
                continue;
            }
            let vendor = fs::read_to_string(entry.path().join("device/vendor"))
                .unwrap_or_default()
                .trim()
                .to_string();
            let device = fs::read_to_string(entry.path().join("device/device"))
                .unwrap_or_default()
                .trim()
                .to_string();
            if vendor.is_empty() && device.is_empty() {
                out.push(name);
            } else {
                out.push(format!("{name} {vendor}:{device}"));
            }
        }
    }
    out
}

pub(crate) fn read_nics() -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir("/sys/class/net") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name != "lo" {
                out.push(name);
            }
        }
    }
    out.sort();
    out
}

pub(crate) fn read_audio_devices(kind: AudioDeviceKind) -> Vec<AudioDevice> {
    let default_name = read_pactl_default_audio_device(kind);
    let mut devices = read_pactl_audio_devices(kind, default_name.as_deref());
    if devices.is_empty() {
        devices = read_wpctl_audio_devices(kind);
    }
    if kind == AudioDeviceKind::Input {
        let filtered = devices
            .iter()
            .filter(|device| !device.name.ends_with(".monitor"))
            .cloned()
            .collect::<Vec<_>>();
        if !filtered.is_empty() {
            devices = filtered;
        }
    }
    devices.sort_by(|a, b| b.is_default.cmp(&a.is_default).then(a.label.cmp(&b.label)));
    devices
}

pub(crate) fn read_pactl_default_audio_device(kind: AudioDeviceKind) -> Option<String> {
    let output = pulse_command_output("pactl", &["info"])?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines().find_map(|line| {
        line.trim()
            .strip_prefix(kind.pactl_default_key())
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    })
}

pub(crate) fn read_pactl_audio_devices(kind: AudioDeviceKind, default_name: Option<&str>) -> Vec<AudioDevice> {
    let Some(output) = pulse_command_output("pactl", &["list", kind.pactl_list_arg()]) else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut devices = Vec::new();
    let mut id = String::new();
    let mut name = String::new();
    let mut label = String::new();
    let header = match kind {
        AudioDeviceKind::Output => "Sink #",
        AudioDeviceKind::Input => "Source #",
    };
    let push_device =
        |devices: &mut Vec<AudioDevice>, id: &mut String, name: &mut String, label: &mut String| {
            if name.is_empty() {
                id.clear();
                label.clear();
                return;
            }
            let display = if label.is_empty() {
                prettify_audio_name(name)
            } else {
                label.clone()
            };
            let is_default = default_name.is_some_and(|default| default == name || default == id);
            devices.push(AudioDevice {
                backend: AudioBackend::Pulse,
                id: id.clone(),
                name: name.clone(),
                label: display,
                is_default,
            });
            id.clear();
            name.clear();
            label.clear();
        };

    for line in text.lines() {
        if let Some(value) = line.trim().strip_prefix(header) {
            push_device(&mut devices, &mut id, &mut name, &mut label);
            id = value.trim().to_string();
        } else if let Some(value) = line.trim().strip_prefix("Name:") {
            name = value.trim().to_string();
        } else if let Some(value) = line.trim().strip_prefix("Description:") {
            label = value.trim().to_string();
        }
    }
    push_device(&mut devices, &mut id, &mut name, &mut label);
    if devices.is_empty() {
        read_pactl_short_audio_devices(kind, default_name)
    } else {
        devices
    }
}

pub(crate) fn read_pactl_short_audio_devices(
    kind: AudioDeviceKind,
    default_name: Option<&str>,
) -> Vec<AudioDevice> {
    let Some(output) = pulse_command_output("pactl", &["list", "short", kind.pactl_list_arg()])
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let id = parts.next()?.to_string();
            let name = parts.next()?.to_string();
            let is_default = default_name.is_some_and(|default| default == name || default == id);
            Some(AudioDevice {
                backend: AudioBackend::Pulse,
                id,
                label: prettify_audio_name(&name),
                name,
                is_default,
            })
        })
        .collect()
}

pub(crate) fn read_wpctl_audio_devices(kind: AudioDeviceKind) -> Vec<AudioDevice> {
    let Some(output) = pulse_command_output("wpctl", &["status"]) else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let wanted = match kind {
        AudioDeviceKind::Output => "Sinks:",
        AudioDeviceKind::Input => "Sources:",
    };
    let mut in_audio = false;
    let mut in_section = false;
    let mut devices = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed == "Audio" {
            in_audio = true;
            in_section = false;
            continue;
        }
        if matches!(trimmed, "Video" | "Settings") {
            in_audio = false;
            in_section = false;
        }
        if !in_audio {
            continue;
        }
        if trimmed.contains(wanted) {
            in_section = true;
            continue;
        }
        if in_section && (trimmed.starts_with("├─") || trimmed.starts_with("└─")) {
            break;
        }
        if !in_section {
            continue;
        }
        let Some(dot) = trimmed.find('.') else {
            continue;
        };
        let prefix = trimmed[..dot].replace(['│', '*'], " ");
        let Some(id) = prefix.split_whitespace().last() else {
            continue;
        };
        if !id.chars().all(|ch| ch.is_ascii_digit()) {
            continue;
        }
        let rest = trimmed[dot + 1..].trim();
        let label = rest
            .split_once("  [")
            .map(|(label, _)| label)
            .or_else(|| rest.split_once(" [").map(|(label, _)| label))
            .unwrap_or(rest)
            .trim();
        if label.is_empty() {
            continue;
        }
        devices.push(AudioDevice {
            backend: AudioBackend::WirePlumber,
            id: id.to_string(),
            name: id.to_string(),
            label: label.to_string(),
            is_default: trimmed.contains('*'),
        });
    }
    devices
}

pub(crate) fn prettify_audio_name(name: &str) -> String {
    name.replace("alsa_output.", "")
        .replace("alsa_input.", "")
        .replace("pci-", "PCI ")
        .replace("usb-", "USB ")
        .replace(['_', '.'], " ")
}

struct AlsaLevel {
    min: i64,
    max: i64,
    current: i64,
    muted: bool,
}

fn alsa_level(text: &str) -> Option<AlsaLevel> {
    let mut range = text.lines().find_map(|l| l.trim().strip_prefix("Limits: Playback "))?.split_whitespace();
    let min: i64 = range.next()?.parse().ok()?;
    if range.next()? != "-" { return None; }
    let max: i64 = range.next()?.parse().ok()?;
    if max <= min { return None; }
    let channels: Vec<_> = text.lines().filter_map(|line| {
        let (channel, raw) = line.trim().split_once(": Playback ")?;
        if matches!(channel, "Limits" | "Capabilities" | "Playback channels") { return None; }
        let raw = raw.trim();
        if !raw.contains('[') { return None; }
        let value: i64 = raw.split_whitespace().next()?.parse().ok()?;
        Some((value.clamp(min, max), raw.contains("[off]")))
    }).collect();
    let current = channels.iter().map(|(n, _)| n).sum::<i64>().checked_div(channels.len() as i64)?;
    Some(AlsaLevel { min, max, current, muted: channels.iter().all(|(_, off)| *off) })
}

fn read_alsa_mixer() -> Option<(AudioTarget, AlsaLevel)> {
    let info = control_output(Command::new("amixer").arg("info"))?;
    if !info.status.success() { return None; }
    let text = String::from_utf8_lossy(&info.stdout);
    let id = text.lines().find(|line| line.starts_with("Card "))?.split('\'').nth(1)?;
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') { return None; }
    // Resolve "default" once; future writes name this exact ALSA card and control.
    let card = format!("hw:{id}");
    for name in ["Master", "Speaker", "PCM"] {
        let output = control_output(Command::new("amixer").args(["-D", &card, "sget", name]))?;
        if output.status.success() {
            if let Some(level) = alsa_level(&String::from_utf8_lossy(&output.stdout)) {
                let target = AudioTarget::Alsa { card, control: name.into(), min: level.min, max: level.max };
                return Some((target, level));
            }
        }
    }
    None
}

/// Read the volume and mute status of the named sink. ALSA exposes a native
/// integer range; Pulse and WirePlumber use 100% and 1.0 respectively.
pub(crate) fn read_audio_level(device: Option<&AudioDevice>) -> (Option<AudioTarget>, Option<u8>, bool) {
    if let Some(device) = device {
        let target = device.target();
        let (level, muted) = match &target {
            AudioTarget::Pulse(name) => {
                let value = pulse_command_output("pactl", &["get-sink-volume", name])
                    .filter(|o| o.status.success()).and_then(|o| parse_first_percent(&String::from_utf8_lossy(&o.stdout)));
                let muted = pulse_command_output("pactl", &["get-sink-mute", name])
                    .is_some_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim().ends_with("yes"));
                (value, muted)
            }
            AudioTarget::WirePlumber(id) => {
                let text = pulse_command_output("wpctl", &["get-volume", id]).filter(|o| o.status.success())
                    .map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
                let value = text.split_whitespace().find_map(|t| t.parse::<f32>().ok())
                    .map(|v| (v * 100.0).round().clamp(0.0, 100.0) as u8);
                (value, text.contains("[MUTED]"))
            }
            AudioTarget::Alsa { .. } => unreachable!(),
        };
        return (Some(target), level, muted);
    }
    if let Some((target, level)) = read_alsa_mixer() {
        let percent = ((level.current - level.min) * 100 + (level.max - level.min) / 2) / (level.max - level.min);
        return (Some(target), Some(percent.clamp(0, 100) as u8), level.muted);
    }
    (None, None, false)
}

pub(crate) fn parse_first_percent(text: &str) -> Option<u8> {
    text.split_whitespace().find_map(|token| {
        token
            .trim_end_matches(',')
            .strip_suffix('%')?
            .parse::<u16>()
            .ok()
            .map(|value| value.min(100) as u8)
    })
}

fn audio_command(program: &str, args: &[&str]) -> bool {
    let mut cmd = Command::new(program);
    cmd.args(args);
    apply_pulse_env_defaults(&mut cmd);
    control_output(&mut cmd).is_some_and(|o| o.status.success())
}

pub(crate) fn set_audio_volume_percent(target: &AudioTarget, percent: u8, current: &impl Fn() -> bool) -> Result<(), String> {
    set_target_volume_with(target, percent, current, audio_command)
}

fn set_target_volume_with(
    target: &AudioTarget, percent: u8, current: &impl Fn() -> bool, mut run: impl FnMut(&str, &[&str]) -> bool,
) -> Result<(), String> {
    if !current() { return Err("Volume selection changed.".into()); }
    let percent = percent.min(100);
    // Exactly one matching backend can write this endpoint, without a default-device alias.
    let ok = match target {
        AudioTarget::Pulse(name) => run("pactl", &["set-sink-volume", name, &format!("{percent}%")]),
        AudioTarget::WirePlumber(id) => run("wpctl", &["set-volume", id, &format!("{:.2}", f32::from(percent) / 100.0)]),
        AudioTarget::Alsa { card, control, min, max } => {
            let raw = min + ((max - min) * i64::from(percent) + 50) / 100;
            run("amixer", &["-D", card, "sset", control, "playback", &raw.to_string()])
        }
    };
    if ok { Ok(()) } else { Err("Could not adjust the selected audio output.".into()) }
}

pub(crate) fn set_default_audio_device(kind: AudioDeviceKind, device: &AudioDevice, current: &impl Fn() -> bool) -> Result<(), String> {
    if !current() { return Err("Audio device selection changed.".into()); }
    let ok = match device.backend {
        AudioBackend::Pulse => audio_command("pactl", &[kind.pactl_set_default_command(), &device.name]),
        AudioBackend::WirePlumber => audio_command("wpctl", &["set-default", &device.id]),
    };
    if !ok { return Err(format!("Could not switch to {}.", device.label)); }
    if device.backend == AudioBackend::Pulse {
        let (list_arg, move_arg) = match kind {
            AudioDeviceKind::Output => ("sink-inputs", "move-sink-input"),
            AudioDeviceKind::Input => ("source-outputs", "move-source-output"),
        };
        if !current() { return Ok(()); }
        if let Some(output) = pulse_command_output("pactl", &["list", "short", list_arg]).filter(|o| o.status.success()) {
            let end = Instant::now() + Duration::from_secs(4);
            for id in String::from_utf8_lossy(&output.stdout).lines().filter_map(|s| s.split_whitespace().next()) {
                if !current() { break; }
                if Instant::now() >= end || !audio_command("pactl", &[move_arg, id, &device.name]) {
                    return Err(format!("Switched to {}. Some existing streams could not be moved.", device.label));
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn read_network_details() -> Vec<String> {
    // One line per real interface ("wld0  up  192.168.1.7/24"), live ones
    // first: the card only has room for four. Tunnels and other non-Ethernet
    // links (sit0, ip6tnl0) are skipped unless they carry an address.
    let mut rows: Vec<(bool, String)> = Vec::new();
    for nic in read_nics() {
        let read = |f: &str| {
            fs::read_to_string(format!("/sys/class/net/{nic}/{f}"))
                .unwrap_or_default()
                .trim()
                .to_string()
        };
        let state = read("operstate");
        let ethernet = read("type") == "1";
        let mut v4 = Vec::new();
        let mut v6 = Vec::new();
        if let Ok(output) = Command::new("ip")
            .args(["-o", "addr", "show", "dev", &nic, "scope", "global"])
            .output()
        {
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                let parts = line.split_whitespace().collect::<Vec<_>>();
                if parts.len() > 3 && parts[2] == "inet" {
                    v4.push(parts[3].to_string());
                } else if parts.len() > 3 && parts[2] == "inet6" {
                    v6.push(parts[3].to_string());
                }
            }
        }
        if !ethernet && v4.is_empty() {
            continue;
        }
        let addr = v4.first().or(v6.first()).cloned().unwrap_or_else(|| "no address".to_string());
        let live = state == "up" && !v4.is_empty();
        rows.push((live, format!("{nic}  {state}  {addr}")));
    }
    rows.sort_by_key(|(live, _)| !*live);
    let mut out = rows.into_iter().map(|(_, line)| line).collect::<Vec<_>>();
    if out.is_empty() {
        out.push("No network devices found".to_string());
    }
    out
}

pub(crate) fn scan_wifi_networks(rescan: bool) -> Result<Vec<WifiNetwork>, String> {
    let rescan_val = if rescan { "yes" } else { "no" };
    let output = Command::new("nmcli")
        .args([
            "-t", "-f", "SSID", "dev", "wifi", "list", "--rescan", rescan_val,
        ])
        .output()
        .map_err(|err| format!("Could not run nmcli Wi-Fi scan: {err}"))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(compact(&format!("Wi-Fi scan failed: {}", err.trim()), 70));
    }

    Ok(parse_wifi_scan(&String::from_utf8_lossy(&output.stdout)))
}

fn parse_wifi_scan(text: &str) -> Vec<WifiNetwork> {
    let mut seen = HashSet::new();
    text.lines().filter_map(|line| {
        let [ssid]: [String; 1] = split_nmcli_line(line).try_into().ok()?;
        if ssid.is_empty() || !seen.insert(ssid.clone()) { return None; }
        Some(WifiNetwork { ssid })
    }).collect()
}

pub(crate) fn connect_wifi_network(ssid: &str, password: &str) -> Result<(), String> {
    let mut cmd = Command::new("nmcli");
    cmd.args(["dev", "wifi", "connect", ssid]);
    if !password.is_empty() {
        cmd.args(["password", password]);
    }
    let output = cmd
        .output()
        .map_err(|err| format!("Could not run nmcli connect: {err}"))?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let message = if stderr.trim().is_empty() {
            stdout.trim()
        } else {
            stderr.trim()
        };
        Err(compact(&format!("Wi-Fi connect failed: {message}"), 70))
    }
}

pub(crate) fn disconnect_current_wifi() -> Result<(), String> {
    let Some(wifi) = read_connected_wifi() else {
        return Err("No connected Wi-Fi to disconnect".to_string());
    };
    let output = Command::new("nmcli")
        .args(["dev", "disconnect", &wifi.device])
        .output()
        .map_err(|err| format!("Could not run nmcli disconnect: {err}"))?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let message = if stderr.trim().is_empty() {
            stdout.trim()
        } else {
            stderr.trim()
        };
        Err(compact(&format!("Wi-Fi disconnect failed: {message}"), 70))
    }
}

pub(crate) fn read_connected_wifi() -> Option<WifiConnection> {
    read_connected_wifi_with(|program, args| {
        let output = Command::new(program).args(args).output().ok()?;
        output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
    })
}

fn read_connected_wifi_with(read: impl Fn(&str, &[&str]) -> Option<String>) -> Option<WifiConnection> {
    let device = read("nmcli", &["-t", "-f", "DEVICE,TYPE,STATE", "dev", "status"])?
        .lines()
        .find_map(|line| {
            let parts = split_nmcli_line(line);
            (parts.len() >= 3 && parts[1] == "wifi" && parts[2] == "connected")
                .then(|| parts[0].clone())
        })?;

    let ap_args = ["-t", "-f", "ACTIVE,SSID", "dev", "wifi", "list", "ifname", &device, "--rescan", "no"];
    let ssid = read("nmcli", &ap_args)
        .and_then(|text| active_wifi_ssid(&text))
        .unwrap_or_else(|| device.clone());
    let ip = read("ip", &["-o", "-4", "addr", "show", "dev", &device])
        .and_then(|text| {
            let mut fields = text.split_whitespace();
            fields.find(|field| *field == "inet")?;
            fields.next().map(str::to_owned)
        });
    Some(WifiConnection { ssid, device, ip })
}

fn active_wifi_ssid(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let [active, ssid]: [String; 2] = split_nmcli_line(line).try_into().ok()?;
        (active == "yes").then_some(ssid)
    })
}

// In terse output only colons and backslashes are escaped. Spaces belong to the field.
fn split_nmcli_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            ':' => fields.push(std::mem::take(&mut field)),
            '\\' if matches!(chars.peek(), Some(':' | '\\')) => field.push(chars.next().unwrap()),
            _ => field.push(ch),
        }
    }
    fields.push(field);
    fields
}

#[cfg(test)]
mod nmcli_tests {
    use super::*;

    #[test]
    fn connected_ssid_and_ip_belong_to_the_same_adapter() {
        let aps = [("wlanB", r"yes:B\\network"), ("wlanA", r"yes: A\:network ")];
        for (first, second, expected_ssid, expected_ip) in [
            ("wlanA", "wlanB", " A:network ", "192.0.2.1/24"),
            ("wlanB", "wlanA", r"B\network", "192.0.2.2/24"),
        ] {
            let connection = read_connected_wifi_with(|program, args| match (program, args) {
                ("nmcli", ["-t", "-f", "DEVICE,TYPE,STATE", "dev", "status"]) =>
                    Some(format!("{first}:wifi:connected\n{second}:wifi:connected")),
                ("nmcli", ["-t", "-f", "ACTIVE,SSID", "dev", "wifi", "list", "ifname", device, "--rescan", "no"]) =>
                    aps.iter().find(|(iface, _)| iface == device).map(|(_, ap)| (*ap).into()),
                ("ip", ["-o", "-4", "addr", "show", "dev", device]) => {
                    let address = match *device {
                        "wlanA" => "192.0.2.1/24",
                        "wlanB" => "192.0.2.2/24",
                        _ => return None,
                    };
                    Some(format!("1: {device} inet {address} scope global"))
                }
                _ => panic!("unexpected command {program} {args:?}"),
            }).unwrap();
            assert_eq!(connection.device, first);
            assert_eq!(connection.ssid, expected_ssid);
            assert_eq!(connection.ip.as_deref(), Some(expected_ip));
        }
    }

    #[test]
    fn terse_fields_keep_literal_separators_backslashes_spaces_and_empty_fields() {
        assert_eq!(split_nmcli_line(r"yes: QA\:Last :lab\\east::"), ["yes", " QA:Last ", r"lab\east", "", ""]);
        assert_eq!(split_nmcli_line(r"lab\\:east"), [r"lab\", "east"]);
        assert_eq!(split_nmcli_line(""), [""]);
    }

    #[test]
    fn scan_and_active_connection_decode_identical_ssids() {
        let scan = ["Cafe", " Cafe ", r"lab\:east", r"lab\\east", " ", "", "Cafe"].join("\n");
        let networks: Vec<_> = parse_wifi_scan(&scan).into_iter().map(|network| network.ssid).collect();
        assert_eq!(networks, ["Cafe", " Cafe ", "lab:east", r"lab\east", " "]);
        for (encoded, expected) in [(r" QA\:Last ", " QA:Last "), (r"lab\\east", r"lab\east")] {
            assert_eq!(active_wifi_ssid(&format!("no:Cafe\nyes:{encoded}")).as_deref(), Some(expected));
            assert_eq!(parse_wifi_scan(encoded)[0].ssid, expected);
        }
    }
}

pub(crate) fn read_wifi_radio_enabled() -> bool {
    if let Ok(output) = Command::new("nmcli").args(["radio", "wifi"]).output() {
        if output.status.success() {
            let status = String::from_utf8_lossy(&output.stdout).trim().to_string();
            return status == "enabled";
        }
    }
    true
}

pub(crate) fn set_wifi_radio_enabled(enabled: bool) -> Result<(), String> {
    let arg = if enabled { "on" } else { "off" };
    let output = Command::new("nmcli")
        .args(["radio", "wifi", arg])
        .output()
        .map_err(|err| format!("Could not run nmcli radio wifi: {err}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

pub(crate) fn password_mask(len: usize) -> String {
    "*".repeat(len.min(32))
}

pub(crate) fn read_bluetooth_devices() -> Vec<String> {
    let Ok(output) = Command::new("bluetoothctl")
        .arg("devices")
        .arg("Connected")
        .output()
    else {
        return Vec::new();
    };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| line.trim_start_matches("Device ").to_string())
        .collect()
}

pub(crate) fn read_autostart_apps() -> Vec<(String, String)> {
    let mut apps = HashMap::new();
    for dir in [
        home_dir().join(".config/autostart"),
        PathBuf::from("/etc/xdg/autostart"),
    ] {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if entry.path().extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let text = fs::read_to_string(entry.path()).unwrap_or_default();
            let name = text
                .lines()
                .find_map(|line| line.strip_prefix("Name=").map(str::to_string))
                .unwrap_or_else(|| entry.file_name().to_string_lossy().to_string());
            apps.entry(entry.file_name().to_string_lossy().into_owned()).or_insert(name);
        }
    }
    let mut apps: Vec<_> = apps.into_iter().collect();
    apps.sort_by(|(id_a, name_a), (id_b, name_b)| name_a.cmp(name_b).then(id_a.cmp(id_b)));
    apps
}

fn settings_dir() -> PathBuf {
    home_dir().join(".config/aurora-wm")
}

/// File name holding the settings of one X display: `:0` and `:0.0` share
/// `settings-display-0.conf`, `host:10` uses `settings-host-10.conf`.
pub(crate) fn display_settings_name(display: &str) -> String {
    let display = display.trim();
    let (host, number) = display.rsplit_once(':').unwrap_or(("", display));
    let number = number.split('.').next().unwrap_or_default();
    let clean = |text: &str| {
        text.chars()
            .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
            .collect::<String>()
    };
    let host = if host.is_empty() { "display".to_string() } else { clean(host) };
    let number = if number.is_empty() { "0".to_string() } else { clean(number) };
    format!("settings-{host}-{number}.conf")
}

/// Settings of the display this process runs on.
pub(crate) fn display_settings_path() -> PathBuf {
    settings_dir().join(display_settings_name(&env::var("DISPLAY").unwrap_or_default()))
}

/// The display's own file, or the older shared `settings.conf` until the
/// display has saved its first settings.
fn settings_read_path() -> PathBuf {
    let own = display_settings_path();
    if own.exists() { own } else { settings_dir().join("settings.conf") }
}

/// The main display sleeps after 10 minutes by default; other displays (nested
/// or remote) never do until a time is chosen on them, whatever the older
/// shared file says.
pub(crate) fn saved_sleep_after_secs() -> u32 {
    let own = display_settings_path();
    let main = own.ends_with("settings-display-0.conf");
    if !main && !own.exists() {
        return 0;
    }
    read_u32_setting("sleep_after_secs", if main { 600 } else { 0 }).min(SLEEP_AFTER_MAX_SECS)
}

pub(crate) fn shared_settings_mtime() -> Option<std::time::SystemTime> {
    fs::metadata(display_settings_path()).and_then(|m| m.modified()).ok()
}

pub(crate) fn read_setting_value(key: &str) -> Option<String> {
    fs::read_to_string(settings_read_path())
        .ok()
        .and_then(|text| {
            text.lines().find_map(|line| {
                let (line_key, value) = line.split_once('=')?;
                (line_key == key).then(|| value.to_string())
            })
        })
}

pub(crate) fn read_u32_setting(key: &str, fallback: u32) -> u32 {
    read_setting_value(key)
        .and_then(|value| value.trim().parse::<u32>().ok())
        .unwrap_or(fallback)
}

/// GTK scale saved in Settings → Display: 1, 2 or 3, or 0 when automatic.
/// Older builds saved `ui_scale_percent`; that is read once and rounded to a
/// whole scale (200 → 2, 125 → 1, 150 → 2).
pub(crate) fn saved_gdk_scale() -> u32 {
    if let Some(value) = read_setting_value("gdk_scale").and_then(|v| v.trim().parse::<u32>().ok()) {
        return if (1..=3).contains(&value) { value } else { 0 };
    }
    match read_u32_setting("ui_scale_percent", 0) {
        pct if pct >= 100 => ((pct + 50) / 100).clamp(1, 3),
        _ => 0,
    }
}

pub(crate) fn read_bool_setting(key: &str, fallback: bool) -> bool {
    read_setting_value(key)
        .and_then(|value| match value.trim() {
            "1" | "true" | "on" | "yes" => Some(true),
            "0" | "false" | "off" | "no" => Some(false),
            _ => None,
        })
        .unwrap_or(fallback)
}

pub(crate) fn read_app_command(kind: DefaultAppKind) -> String {
    read_setting_value(kind.key()).unwrap_or_default()
}

pub(crate) fn save_app_commands(settings: &SettingsState) -> AnyResult<()> {
    let path = display_settings_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let clean = |command: &str| command.replace(['\n', '\r'], "");
    // Other Aurora processes poll this file: replace it atomically so they
    // never read a partly written copy.
    let tmp = path.with_extension(format!("conf.{}.tmp", std::process::id()));
    fs::write(
        &tmp,
        format!(
            "terminal={}\nbrowser={}\nphoto={}\nvideo={}\nsleep_after_secs={}\nbrightness_percent={}\ncompositor_enabled={}\ndock_in_topbar={}\nauto_power_saver_enabled={}\nauto_power_saver_minutes={}\nshortcut_folder={}\nshortcut_terminal={}\nshortcut_clipboard={}\nshortcut_screenshot={}\ngdk_scale={}\ntopbar_keyboard={}\ntopbar_clipboard={}\ntopbar_screenshot={}\ntopbar_recording={}\ntopbar_display={}\ntopbar_audio={}\ntopbar_wifi={}\ntouchpad_tap_to_click={}\nwallpaper={}\n",
            clean(&settings.terminal_command),
            clean(&settings.browser_command),
            clean(&settings.photo_command),
            clean(&settings.video_command),
            settings.sleep_after_secs.min(SLEEP_AFTER_MAX_SECS),
            settings.brightness_percent.clamp(10, 100),
            u8::from(settings.compositor_enabled),
            u8::from(settings.dock_in_topbar),
            u8::from(settings.auto_power_saver_enabled),
            settings
                .auto_power_saver_minutes
                .clamp(AUTO_POWER_SAVER_MIN_MINUTES, AUTO_POWER_SAVER_MAX_MINUTES),
            shortcut_setting_string(settings.shortcuts.folder),
            shortcut_setting_string(settings.shortcuts.terminal),
            shortcut_setting_string(settings.shortcuts.clipboard),
            shortcut_setting_string(settings.shortcuts.screenshot),
            settings.gdk_scale,
            u8::from(settings.topbar_icons.keyboard),
            u8::from(settings.topbar_icons.clipboard),
            u8::from(settings.topbar_icons.screenshot),
            u8::from(settings.topbar_icons.recording),
            u8::from(settings.topbar_icons.display),
            u8::from(settings.topbar_icons.audio),
            u8::from(settings.topbar_icons.wifi),
            u8::from(settings.input.tap_to_click),
            WALLPAPERS
                .get(settings.wallpaper_index)
                .unwrap_or(&WALLPAPERS[DEFAULT_WALLPAPER_INDEX])
                .name,
        ),
    )?;
    fs::rename(&tmp, &path)?;
    Ok(())
}

pub(crate) fn read_current_power_mode() -> Option<PowerMode> {
    let output = Command::new("powerprofilesctl").arg("get").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let value = String::from_utf8_lossy(&output.stdout);
    PowerMode::from_command_value(value.trim())
}

pub(crate) fn current_power_mode_cached_or_refresh() -> Option<PowerMode> {
    if power_mode_cache_fresh() {
        return read_cached_power_mode();
    }

    if let Some(_lock) = try_tmp_file_lock(
        POWER_PROFILE_LOCK_PATH,
        IDLE_CHECK_INTERVAL + Duration::from_secs(5),
    ) {
        if power_mode_cache_fresh() {
            return read_cached_power_mode();
        }
        if let Some(mode) = read_current_power_mode() {
            let _ = write_power_mode_cache(mode);
            return Some(mode);
        }
    }

    read_cached_power_mode()
}

pub(crate) fn power_mode_cache_fresh() -> bool {
    file_age(POWER_PROFILE_CACHE_PATH).is_some_and(|age| age < IDLE_CHECK_INTERVAL)
}

pub(crate) fn read_cached_power_mode() -> Option<PowerMode> {
    let text = fs::read_to_string(POWER_PROFILE_CACHE_PATH).ok()?;
    PowerMode::from_command_value(text.trim())
}

pub(crate) fn write_power_mode_cache(mode: PowerMode) -> AnyResult<()> {
    fs::write(
        POWER_PROFILE_CACHE_PATH,
        format!("{}\n", mode.command_value()),
    )?;
    Ok(())
}

pub(crate) struct TmpFileLock {
    pub(crate) path: &'static str,
}

impl Drop for TmpFileLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.path);
    }
}

pub(crate) fn try_tmp_file_lock(path: &'static str, stale_after: Duration) -> Option<TmpFileLock> {
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(_) => Some(TmpFileLock { path }),
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
            if file_age(path).is_some_and(|age| age > stale_after) {
                let _ = fs::remove_file(path);
                fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(path)
                    .ok()
                    .map(|_| TmpFileLock { path })
            } else {
                None
            }
        }
        Err(_) => None,
    }
}

/// Every Aurora WM on this machine (any display, any user) shares one power
/// profile, so at most one of them runs the auto power saver: the process
/// holding an exclusive `flock` on this file. The kernel releases the lock
/// when that process exits or execs, and another enabled WM takes over.
/// Another power manager can take the same lock to keep Aurora's saver idle.
pub(crate) const POWER_SAVER_CONTROLLER_LOCK: &str = "/tmp/aurora-power-saver.lock";

pub(crate) fn try_power_saver_controller(path: &str) -> Option<fs::File> {
    use std::io::{Seek, Write};
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;
    let (mut file, writable) = match fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o666)
        .open(path)
    {
        Ok(file) => (file, true),
        // Created by another account: a read-only descriptor can still lock.
        Err(_) => (fs::File::open(path).ok()?, false),
    };
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return None;
    }
    if writable {
        let _ = file.set_len(0);
        let _ = file.rewind();
        let _ = writeln!(file, "{}", std::process::id());
    }
    Some(file)
}

/// The PID recorded by the current controller, if any process holds the lock.
pub(crate) fn power_saver_controller_pid(path: &str) -> Option<u32> {
    use std::os::fd::AsRawFd;
    let file = fs::File::open(path).ok()?;
    // A free lock means nobody controls; release the probe at once.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) } == 0 {
        return None;
    }
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

pub(crate) fn touch_notidle_marker() -> AnyResult<()> {
    if file_age(NOT_IDLE_MARKER_PATH).is_some_and(|age| age < Duration::from_secs(1)) {
        return Ok(());
    }
    fs::write(NOT_IDLE_MARKER_PATH, b"notidle\n")?;
    Ok(())
}

pub(crate) fn notidle_marker_age() -> Option<Duration> {
    file_age(NOT_IDLE_MARKER_PATH)
}

pub(crate) fn file_age(path: &str) -> Option<Duration> {
    fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()?
        .elapsed()
        .ok()
}

const DESKTOP_ENTRIES_REFRESH_INTERVAL: Duration = Duration::from_secs(30);
type DesktopEntrySources = Vec<(PathBuf, u64, Option<std::time::SystemTime>)>;

struct DesktopEntriesCache {
    entries: std::sync::Arc<[DesktopEntry]>,
    sources: DesktopEntrySources,
    checked_at: Instant,
    refreshing: bool,
}

impl DesktopEntriesCache {
    fn needs_refresh(&self, now: Instant) -> bool {
        !self.refreshing && now.saturating_duration_since(self.checked_at) >= DESKTOP_ENTRIES_REFRESH_INTERVAL
    }
}

fn desktop_entry_dirs() -> Vec<PathBuf> {
    vec![
        home_dir().join(".local/share/applications"),
        PathBuf::from("/usr/local/share/applications"),
        PathBuf::from("/usr/share/applications"),
    ]
}

fn desktop_entry_sources(dirs: &[PathBuf]) -> DesktopEntrySources {
    let mut paths = dirs.to_vec();
    for dir in dirs {
        if let Ok(entries) = fs::read_dir(dir) {
            paths.extend(entries.flatten().map(|entry| entry.path())
                .filter(|path| path.extension().and_then(|extension| extension.to_str()) == Some("desktop")));
        }
    }
    paths.sort_unstable();
    paths.into_iter().map(|path| {
        let metadata = fs::metadata(&path).ok();
        let size = metadata.as_ref().map(|metadata| metadata.len()).unwrap_or(0);
        let modified = metadata.and_then(|metadata| metadata.modified().ok());
        (path, size, modified)
    }).collect()
}

/// Startup discovery prewarms this shared snapshot. Menus never reread desktop
/// files synchronously; installation and file edits are checked off-thread.
pub(crate) fn cached_desktop_entries() -> std::sync::Arc<[DesktopEntry]> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<DesktopEntriesCache>> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| {
        let sources = desktop_entry_sources(&desktop_entry_dirs());
        std::sync::Mutex::new(DesktopEntriesCache {
            entries: read_desktop_entries_uncached().into(),
            sources,
            checked_at: Instant::now(),
            refreshing: false,
        })
    });
    let mut state = cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let snapshot = std::sync::Arc::clone(&state.entries);
    if state.needs_refresh(Instant::now()) {
        state.refreshing = true;
        state.checked_at = Instant::now();
        drop(state);
        let spawned = thread::Builder::new().name("aurora-app-catalog".into())
            .stack_size(256 * 1024).spawn(move || {
                let sources = desktop_entry_sources(&desktop_entry_dirs());
                let changed = cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).sources != sources;
                let replacement = changed.then(|| std::sync::Arc::<[DesktopEntry]>::from(read_desktop_entries_uncached()));
                let mut state = cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                if let Some(entries) = replacement { state.entries = entries; }
                state.sources = sources;
                state.checked_at = Instant::now();
                state.refreshing = false;
            });
        if spawned.is_err() {
            cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).refreshing = false;
        }
    }
    snapshot
}

pub(crate) fn read_desktop_entries() -> Vec<DesktopEntry> {
    cached_desktop_entries().to_vec()
}

fn read_desktop_entries_uncached() -> Vec<DesktopEntry> {
    let mut entries = Vec::new();
    for dir in desktop_entry_dirs() {
        let Ok(read_dir) = fs::read_dir(dir) else {
            continue;
        };
        for entry in read_dir.flatten() {
            if entry.path().extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let text = fs::read_to_string(entry.path()).unwrap_or_default();
            if text.lines().any(|line| line == "NoDisplay=true") {
                continue;
            }
            let name = text
                .lines()
                .find_map(|line| line.strip_prefix("Name=").map(str::to_string))
                .unwrap_or_else(|| entry.file_name().to_string_lossy().to_string());
            let cats = text
                .lines()
                .find_map(|line| line.strip_prefix("Categories=").map(str::to_string))
                .unwrap_or_default();
            let mime_types = text
                .lines()
                .find_map(|line| line.strip_prefix("MimeType=").map(str::to_string))
                .unwrap_or_default();
            let keywords = text
                .lines()
                .find_map(|line| line.strip_prefix("Keywords=").map(str::to_string))
                .unwrap_or_default();
            let command = text
                .lines()
                .find_map(|line| line.strip_prefix("Exec=").map(clean_desktop_command))
                .unwrap_or_default();
            let category = if cats.contains("Network") {
                "Internet"
            } else if cats.contains("System") || cats.contains("Settings") {
                "System"
            } else if cats.contains("Utility") || cats.contains("Development") {
                "Program"
            } else if cats.contains("Audio") || cats.contains("Video") || cats.contains("Graphics")
            {
                "Media"
            } else {
                "Other"
            }
            .to_string();
            entries.push(DesktopEntry {
                name,
                category,
                command,
                categories: cats,
                mime_types,
                keywords,
            });
        }
    }
    entries.sort_by(|a, b| {
        let rank = |category: &str| match category {
            "Internet" => 0,
            "System" => 1,
            "Program" => 2,
            "Media" => 3,
            _ => 4,
        };
        rank(&a.category)
            .cmp(&rank(&b.category))
            .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    entries
}

pub(crate) fn clean_desktop_command(value: &str) -> String {
    value
        .split_whitespace()
        .map(|arg| {
            ["%f", "%F", "%u", "%U", "%i", "%c", "%k"]
                .iter()
                .fold(arg.to_string(), |clean, field| clean.replace(field, ""))
        })
        .filter(|arg| !arg.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn discover_installed_apps() -> (
    Vec<InstalledApp>,
    Vec<InstalledApp>,
    Vec<InstalledApp>,
    Vec<InstalledApp>,
) {
    let entries = read_desktop_entries();
    (
        installed_apps(DefaultAppKind::Terminal, &entries),
        installed_apps(DefaultAppKind::Browser, &entries),
        installed_apps(DefaultAppKind::Photo, &entries),
        installed_apps(DefaultAppKind::Video, &entries),
    )
}

pub(crate) fn installed_apps(kind: DefaultAppKind, entries: &[DesktopEntry]) -> Vec<InstalledApp> {
    let mut apps = Vec::new();
    if kind == DefaultAppKind::Terminal {
        for command in TERMINAL_FALLBACKS {
            if command_exists(command) {
                push_installed_app(&mut apps, command.to_string(), command.to_string());
            }
        }
    }
    for entry in entries {
        if entry.command.is_empty() || !command_can_launch(&entry.command) {
            continue;
        }
        let command_lower = entry.command.to_ascii_lowercase();
        let name_lower = entry.name.to_ascii_lowercase();
        let matches = match kind {
            DefaultAppKind::Terminal => {
                entry.categories.contains("TerminalEmulator")
                    || [
                        "terminal",
                        "konsole",
                        "xterm",
                        "kitty",
                        "alacritty",
                        "wezterm",
                    ]
                    .iter()
                    .any(|term| name_lower.contains(term) || command_lower.contains(term))
            }
            DefaultAppKind::Browser => {
                entry.categories.contains("WebBrowser")
                    || entry.mime_types.contains("x-scheme-handler/http")
            }
            DefaultAppKind::Photo => entry.mime_types.contains("image/"),
            DefaultAppKind::Video => entry.mime_types.contains("video/"),
        };
        if matches {
            push_installed_app(&mut apps, entry.name.clone(), entry.command.clone());
        }
    }
    if kind != DefaultAppKind::Terminal {
        apps.sort_by(|left, right| left.name.cmp(&right.name));
    }
    apps
}

pub(crate) fn push_installed_app(apps: &mut Vec<InstalledApp>, name: String, command: String) {
    if apps.iter().any(|app| app.command == command) {
        return;
    }
    apps.push(InstalledApp { name, command });
}

pub(crate) fn command_can_launch(command: &str) -> bool {
    let executable = command
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .trim_matches(['\'', '"']);
    let path = Path::new(executable);
    if path.is_absolute() {
        path.exists()
    } else {
        command_exists(executable)
    }
}

/// Byte counters per interface (name, rx, tx), excluding loopback.
pub(crate) fn read_nic_totals() -> Vec<(String, u64, u64)> {
    let Ok(text) = fs::read_to_string("/proc/net/dev") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in text.lines().skip(2) {
        let Some((iface, data)) = line.split_once(':') else {
            continue;
        };
        let name = iface.trim();
        if name == "lo" {
            continue;
        }
        let nums: Vec<u64> = data
            .split_whitespace()
            .filter_map(|p| p.parse::<u64>().ok())
            .collect();
        if nums.len() >= 16 {
            out.push((name.to_string(), nums[0], nums[8]));
        }
    }
    out
}

pub(crate) fn read_net_totals() -> Option<NetTotals> {
    let text = fs::read_to_string("/proc/net/dev").ok()?;
    let mut rx = 0u64;
    let mut tx = 0u64;
    for line in text.lines().skip(2) {
        let Some((iface, data)) = line.split_once(':') else {
            continue;
        };
        if iface.trim() == "lo" {
            continue;
        }
        let nums: Vec<u64> = data
            .split_whitespace()
            .filter_map(|p| p.parse::<u64>().ok())
            .collect();
        if nums.len() >= 16 {
            rx = rx.saturating_add(nums[0]);
            tx = tx.saturating_add(nums[8]);
        }
    }
    Some(NetTotals {
        rx,
        tx,
        at: Instant::now(),
    })
}

#[derive(Clone)]
pub(crate) struct BatteryReading {
    pub(crate) description: String,
    pub(crate) watts: Option<f64>,
}

impl BatteryReading {
    pub(crate) fn wattage_label(&self) -> String {
        self.watts.map(|w| format!("{w:.1} W")).unwrap_or_default()
    }
}

#[derive(Clone)]
pub(crate) struct BatteryStatus {
    pub(crate) readings: Vec<BatteryReading>,
}

impl BatteryStatus {
    pub(crate) fn summary(&self) -> String {
        self.readings.iter().map(|r| {
            match r.watts {
                Some(_) => format!("{} · {}", r.description, r.wattage_label()),
                None => r.description.clone(),
            }
        }).collect::<Vec<_>>().join(" · ")
    }
}

pub(crate) fn read_battery() -> Option<BatteryStatus> {
    battery_summary(Path::new("/sys/class/power_supply"))
}

fn battery_summary(root: &Path) -> Option<BatteryStatus> {
    let read = |path: &Path, key: &str| fs::read_to_string(path.join(key)).ok().map(|s| s.trim().to_owned());
    let mut batteries = Vec::new();
    let mut plugged = None;
    for supply in fs::read_dir(root).ok()?.flatten() {
        let path = supply.path();
        if read(&path, "scope").as_deref() == Some("Device") { continue; }
        match read(&path, "type").as_deref() {
            Some("Battery") if read(&path, "present").as_deref() != Some("0") => batteries.push(path),
            Some(kind) if kind == "Mains" || kind.starts_with("USB") || matches!(kind, "Wireless" | "UPS") => {
                if let Some(value @ ("0" | "1")) = read(&path, "online").as_deref() {
                    plugged = Some(plugged.unwrap_or(false) || value == "1");
                }
            }
            _ => {}
        }
    }
    let adapter = match plugged {
        Some(true) => "Plugged in", Some(false) => "Unplugged", None => "AC state unavailable",
    };
    if batteries.is_empty() {
        return plugged.map(|_| BatteryStatus { readings: vec![BatteryReading {
            description: format!("{adapter} · No system battery"), watts: None,
        }] });
    }
    batteries.sort();
    let multiple = batteries.len() > 1;
    let mut readings = Vec::new();
    for path in batteries {
        let number = |key: &str| read(&path, key).and_then(|s| s.parse::<i64>().ok()).map(|n| n as f64);
        let state = read(&path, "status").unwrap_or_else(|| "State unavailable".into());
        let capacity = number("capacity").filter(|n| (0.0..=100.0).contains(n));
        let mut label = if multiple { format!("{} ", path.file_name()?.to_string_lossy()) } else { String::new() };
        if let Some(percent) = capacity { label.push_str(&format!("{percent:.0}% ")); }
        label.push_str(&state);
        let mut description = if readings.is_empty() { format!("{adapter} · {label}") } else { label };
        let watts = number("power_now").map(|uw| uw.abs() / 1e6).or_else(|| {
            Some(number("current_now")?.abs() * number("voltage_now").filter(|v| *v > 0.0)? / 1e12)
        });
        if let Some(w) = watts {
            if w > 0.0 && state == "Discharging" {
                let wh = number("energy_now").map(|e| e / 1e6).or_else(|| {
                    Some(number("charge_now")? * number("voltage_now")? / 1e12)
                });
                if let Some(wh) = wh.filter(|e| *e > 0.0) {
                    let minutes = (wh / w * 60.0) as u64;
                    description.push_str(&format!(" · ~{}h {:02}m left", minutes / 60, minutes % 60));
                }
            }
        } else {
            description.push_str(" · Battery watts unavailable");
        }
        readings.push(BatteryReading { description, watts });
    }
    Some(BatteryStatus { readings })
}

pub(crate) fn format_kib(kib: u64) -> String {
    if kib >= 1024 * 1024 {
        format!("{:.1} GiB", kib as f64 / 1024.0 / 1024.0)
    } else if kib >= 1024 {
        format!("{:.0} MiB", kib as f64 / 1024.0)
    } else {
        format!("{kib} KiB")
    }
}

pub(crate) fn format_bps(value: f64) -> String {
    if value >= 1024.0 * 1024.0 {
        format!("{:.1} MB/s", value / 1024.0 / 1024.0)
    } else if value >= 1024.0 {
        format!("{:.1} KB/s", value / 1024.0)
    } else {
        format!("{value:.0} B/s")
    }
}

#[cfg(test)]
mod desktop_catalog_cache_tests {
    use super::*;

    #[test]
    fn warm_catalog_shares_storage_and_refresh_is_throttled() {
        let first = cached_desktop_entries();
        let second = cached_desktop_entries();
        assert!(std::sync::Arc::ptr_eq(&first, &second));
        let now = Instant::now();
        let mut cache = DesktopEntriesCache {
            entries: first,
            sources: Vec::new(),
            checked_at: now,
            refreshing: false,
        };
        assert!(!cache.needs_refresh(now + DESKTOP_ENTRIES_REFRESH_INTERVAL - Duration::from_millis(1)));
        assert!(cache.needs_refresh(now + DESKTOP_ENTRIES_REFRESH_INTERVAL));
        cache.refreshing = true;
        assert!(!cache.needs_refresh(now + DESKTOP_ENTRIES_REFRESH_INTERVAL * 2));
    }

    #[test]
    fn source_fingerprint_detects_installs_edits_and_removals() {
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let directory = env::temp_dir().join(format!("aurora-catalog-cache-{}-{nonce}", process::id()));
        fs::create_dir_all(&directory).unwrap();
        let dirs = [directory.clone()];
        let empty = desktop_entry_sources(&dirs);
        let application = directory.join("example.desktop");
        fs::write(&application, "[Desktop Entry]\nName=Example\nExec=example\n").unwrap();
        let installed = desktop_entry_sources(&dirs);
        assert_ne!(installed, empty);
        fs::write(&application, "[Desktop Entry]\nName=Renamed Example\nExec=example --new\n").unwrap();
        let edited = desktop_entry_sources(&dirs);
        assert_ne!(edited, installed);
        fs::remove_file(&application).unwrap();
        let removed = desktop_entry_sources(&dirs);
        assert_ne!(removed, edited);
        assert!(removed.iter().all(|(path, _, _)| path != &application));
        fs::remove_dir_all(directory).unwrap();
    }
}

pub(crate) fn read_cpu_mhz() -> Option<ClockRate> {
    cpu_mhz_from(Path::new("/sys/devices/system/cpu/cpufreq"), Path::new("/proc/cpuinfo"))
}

fn cpu_mhz_from(policies: &Path, cpuinfo: &Path) -> Option<ClockRate> {
    let readings = fs::read_dir(policies).into_iter().flatten().flatten().filter_map(|entry| {
        entry.file_name().to_str()?.strip_prefix("policy")?.parse::<u32>().ok()?;
        let policy = entry.path();
        let read_mhz = |key: &str| {
            let khz = fs::read_to_string(policy.join(key)).ok()?.trim().parse::<u64>().ok()?;
            valid_cpu_mhz(khz as f64 / 1000.0)
        };
        let (mhz, selected) = if let Some(mhz) = read_mhz("cpuinfo_avg_freq").or_else(|| read_mhz("cpuinfo_cur_freq")) {
            (mhz, false)
        } else {
            let driver = fs::read_to_string(policy.join("scaling_driver")).ok()?;
            // intel_pstate reports the sampled P-state. Apple exposes its selected
            // operating point here when the hardware read-back is restricted.
            let selected = match driver.trim() {
                "intel_pstate" => false,
                "apple-cpufreq" | "qcom-cpufreq-hw" | "mediatek-cpufreq-hw" => true,
                _ => return None,
            };
            (read_mhz("scaling_cur_freq")?, selected)
        };
        // A policy can cover several online CPUs sharing a frequency domain.
        let cpus = fs::read_to_string(policy.join("affected_cpus"))
            .map(|list| list.split_ascii_whitespace().count()).unwrap_or(1);
        Some((mhz, cpus, selected))
    });
    mean_cpu_mhz(readings).or_else(|| {
        let info = fs::read_to_string(cpuinfo).ok()?;
        mean_cpu_mhz(info.lines().filter_map(|line| {
            let (key, value) = line.split_once(':')?;
            if key.trim() != "cpu MHz" { return None; }
            Some((valid_cpu_mhz(value.trim().parse().ok()?)?, 1, false))
        }))
    })
}

fn valid_cpu_mhz(mhz: f64) -> Option<f64> {
    (1.0..=f64::from(u32::MAX)).contains(&mhz).then_some(mhz)
}

fn mean_cpu_mhz(readings: impl Iterator<Item = (f64, usize, bool)>) -> Option<ClockRate> {
    let (mut sum, mut count, mut any_selected) = (0.0, 0, false);
    for (mhz, cpus, selected) in readings {
        sum += mhz * cpus as f64;
        count += cpus;
        any_selected |= cpus > 0 && selected;
    }
    if count == 0 { return None; }
    let mhz = (sum / count as f64).round() as u32;
    Some(if any_selected { ClockRate::Selected(mhz) } else { ClockRate::Observed(mhz) })
}

/// Battery state for the topbar (re-read every idle tick; two tiny sysfs reads).
pub(crate) fn read_topbar_status() -> TopbarStatus {
    let read = |path: &std::path::Path| fs::read_to_string(path).ok().map(|s| s.trim().to_string());
    let mut status = TopbarStatus::default();
    if let Ok(entries) = fs::read_dir("/sys/class/power_supply") {
        for entry in entries.flatten() {
            let path = entry.path();
            match read(&path.join("type")).as_deref() {
                Some("Battery") if status.battery_pct.is_none() => {
                    status.battery_pct = read(&path.join("capacity"))
                        .and_then(|v| v.parse::<u32>().ok())
                        .map(|v| v.min(100) as u8);
                    let state = read(&path.join("status")).unwrap_or_default();
                    status.charging |= matches!(state.as_str(), "Charging" | "Full");
                }
                Some("Mains" | "USB") => {
                    status.charging |= read(&path.join("online")).as_deref() == Some("1");
                }
                _ => {}
            }
        }
    }
    status
}

pub(crate) fn format_gb(kib: u64) -> String {
    let gb = kib as f64 / 1024.0 / 1024.0;
    if gb >= 10.0 { format!("{gb:.0} GB") } else { format!("{gb:.1} GB") }
}

pub(crate) fn clock_and_load(clock: Option<ClockRate>, load: String) -> String {
    match clock {
        Some(rate) => format!("{}  {load}", rate.label()),
        None => load,
    }
}

#[cfg(test)]
mod cpu_clock_tests {
    use super::*;

    #[test]
    fn cpu_clock_averages_online_observations_and_preserves_unknown() {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let policies = env::temp_dir().join(format!("aurora-cpu-clock-{}-{stamp}", process::id()));
        let info = policies.join("cpuinfo");
        let p0 = policies.join("policy0");
        let p2 = policies.join("policy2");
        fs::create_dir_all(&p0).unwrap();
        fs::create_dir_all(&p2).unwrap();
        fs::write(p0.join("scaling_cur_freq"), "5400000").unwrap();
        fs::write(p0.join("scaling_driver"), "intel_cpufreq").unwrap();
        assert_eq!(cpu_mhz_from(&policies, &info), None);
        fs::write(&info, "cpu MHz\t: 817.125\ncpu MHz\t: 3050.55\ncpu MHz\t: NaN\n").unwrap();
        assert_eq!(cpu_mhz_from(&policies, &info), Some(ClockRate::Observed(1934)));
        fs::write(p0.join("scaling_driver"), "intel_pstate").unwrap();
        fs::write(p0.join("scaling_cur_freq"), "800000").unwrap();
        fs::write(p2.join("cpuinfo_cur_freq"), "3400000").unwrap();
        assert_eq!(cpu_mhz_from(&policies, &info), Some(ClockRate::Observed(2100)));
        fs::write(p0.join("affected_cpus"), "0 1 3\n").unwrap();
        fs::write(p2.join("affected_cpus"), "2\n").unwrap();
        assert_eq!(cpu_mhz_from(&policies, &info), Some(ClockRate::Observed(1450)));
        fs::write(p0.join("cpuinfo_cur_freq"), "4000000").unwrap();
        fs::write(p0.join("cpuinfo_avg_freq"), "2100000").unwrap();
        assert_eq!(cpu_mhz_from(&policies, &info), Some(ClockRate::Observed(2425)));
        fs::write(p2.join("affected_cpus"), "\n").unwrap();
        assert_eq!(cpu_mhz_from(&policies, &info), Some(ClockRate::Observed(2100)));
        fs::remove_file(p0.join("cpuinfo_avg_freq")).unwrap();
        fs::remove_file(p0.join("cpuinfo_cur_freq")).unwrap();
        fs::write(p0.join("scaling_driver"), "apple-cpufreq").unwrap();
        fs::write(p0.join("scaling_max_freq"), "2200000").unwrap();
        assert_eq!(cpu_mhz_from(&policies, &info), Some(ClockRate::Selected(800)));
        fs::write(p0.join("cpuinfo_cur_freq"), "756000").unwrap();
        assert_eq!(cpu_mhz_from(&policies, &info), Some(ClockRate::Observed(756)));
        fs::remove_dir_all(policies).unwrap();
    }
}

#[cfg(test)]
mod audio_calibration_tests {
    use super::*;

    #[test]
    fn failed_endpoint_a_has_no_default_or_alternate_backend_write() {
        let target = AudioTarget::Pulse("speaker-A".into());
        let mut calls = Vec::new();
        let current = std::cell::Cell::new(true);
        let result = set_target_volume_with(&target, 59, &|| current.get(), |program, args| {
            calls.push((program.to_owned(), args.join(" ")));
            current.set(false); // UI now selects B while this command fails.
            false
        });
        assert!(result.is_err());
        assert_eq!(calls, vec![("pactl".to_owned(), "set-sink-volume speaker-A 59%".to_owned())]);
        let result = set_target_volume_with(&target, 80, &|| false, |_, _| panic!("obsolete operation wrote a device"));
        assert!(result.is_err());
    }

    #[test]
    fn reads_native_playback_limits_and_muted_channels() {
        let level = alsa_level("Limits: Playback 16 - 127\nFront Left: Playback 75 [off]\nFront Right: Playback 77 [off]").unwrap();
        assert_eq!((level.min, level.max, level.current, level.muted), (16, 127, 76, true));
        assert!(alsa_level("Limits: Playback 0 - 0").is_none());
        assert!(alsa_level("Limits: Playback 16 - 127").is_none());
        let mono = alsa_level("Limits: Playback 0 - 127\nMono: Playback 127 [100%] [off]").unwrap();
        assert_eq!((mono.current, mono.muted), (127, true));
        let mixed = alsa_level("Limits: Playback 0 - 127\nFront Left: Playback 100 [on]\nFront Right: Playback 50 [off]").unwrap();
        assert_eq!((mixed.current, mixed.muted), (75, false));
    }
}

#[cfg(test)]
mod battery_tests {
    use super::*;

    #[test]
    fn battery_state_direction_and_microunits_are_independent_of_adapter_power() {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("aurora-battery-{}-{stamp}", process::id()));
        fs::create_dir(&root).unwrap();
        let ac = root.join("AC");
        let bat = root.join("BAT0");
        fs::create_dir_all(&ac).unwrap();
        for (k, v) in [("type", "Mains"), ("online", "1"), ("power_now", "65000000")] { fs::write(ac.join(k), v).unwrap(); }
        assert_eq!(battery_summary(&root).map(|b| b.summary()).as_deref(), Some("Plugged in · No system battery"));
        fs::create_dir_all(&bat).unwrap();
        for (k, v) in [("type", "Battery"), ("capacity", "52"), ("status", "Charging"), ("current_now", "-2000000"), ("voltage_now", "12000000")] {
            fs::write(bat.join(k), v).unwrap();
        }
        assert_eq!(battery_summary(&root).map(|b| b.summary()).as_deref(), Some("Plugged in · 52% Charging · 24.0 W"));
        fs::write(ac.join("online"), "0").unwrap();
        fs::write(bat.join("status"), "Discharging").unwrap();
        fs::write(bat.join("power_now"), "-7200000").unwrap();
        assert_eq!(battery_summary(&root).map(|b| b.summary()).as_deref(), Some("Unplugged · 52% Discharging · 7.2 W"));
        fs::write(bat.join("power_now"), "0").unwrap();
        fs::write(bat.join("status"), "Full").unwrap();
        assert!(battery_summary(&root).unwrap().summary().contains("Full · 0.0 W"));
        fs::remove_file(bat.join("power_now")).unwrap();
        fs::remove_file(bat.join("current_now")).unwrap();
        let missing = battery_summary(&root).unwrap();
        assert!(missing.summary().contains("Battery watts unavailable"));
        assert!(missing.readings[0].watts.is_none());

        fs::write(bat.join("power_now"), "-7200000").unwrap();
        fs::write(bat.join("status"), "Discharging").unwrap();
        let second = root.join("BAT1");
        fs::create_dir(&second).unwrap();
        for (k, v) in [("type", "Battery"), ("status", "Charging"), ("power_now", "11000000")] {
            fs::write(second.join(k), v).unwrap();
        }
        let multiple = battery_summary(&root).unwrap();
        assert_eq!(multiple.readings.len(), 2);
        assert_eq!((&*multiple.readings[0].description, multiple.readings[0].watts), ("Unplugged · BAT0 52% Discharging", Some(7.2)));
        assert_eq!((&*multiple.readings[1].description, multiple.readings[1].watts), ("BAT1 Charging", Some(11.0)));
        fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod power_saver_controller_tests {
    use super::*;

    #[test]
    fn one_controller_at_a_time_and_released_on_drop() {
        let path = std::env::temp_dir().join(format!("aurora-psc-test-{}.lock", std::process::id()));
        let path = path.to_str().unwrap().to_string();
        let first = try_power_saver_controller(&path).expect("first controller");
        assert!(try_power_saver_controller(&path).is_none(), "second process must wait");
        assert_eq!(power_saver_controller_pid(&path), Some(std::process::id()));
        drop(first);
        assert_eq!(power_saver_controller_pid(&path), None);
        let second = try_power_saver_controller(&path).expect("takes over after release");
        drop(second);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn wallpaper_defaults_to_violet_rooftop_and_reads_saved_choice() {
        assert_eq!(WALLPAPERS[DEFAULT_WALLPAPER_INDEX].name, "Violet rooftop");
        assert_eq!(wallpaper_index_from_setting(None), 2);
        assert_eq!(wallpaper_index_from_setting(Some("")), 2);
        assert_eq!(wallpaper_index_from_setting(Some("Glass morning")), 1);
        assert_eq!(wallpaper_index_from_setting(Some("signal shore")), 0);
        assert_eq!(wallpaper_index_from_setting(Some("1")), 1);
        assert_eq!(wallpaper_index_from_setting(Some("missing")), 2);
        assert_eq!(wallpaper_index_from_setting(Some("9")), 2);
    }
}

#[cfg(test)]
mod display_settings_tests {
    use super::display_settings_name;

    #[test]
    fn each_display_has_its_own_file_and_screens_share_it() {
        assert_eq!(display_settings_name(":0"), "settings-display-0.conf");
        assert_eq!(display_settings_name(":0.1"), "settings-display-0.conf");
        assert_eq!(display_settings_name(":100"), "settings-display-100.conf");
        assert_eq!(display_settings_name("host:10.0"), "settings-host-10.conf");
        assert_eq!(display_settings_name("../x:1"), "settings-___x-1.conf");
        assert_eq!(display_settings_name(""), "settings-display-0.conf");
    }
}

#[cfg(test)]
mod arm_tests {
    use super::cpu_model_from;

    #[test]
    fn arm_chips_are_named_by_their_cores() {
        let core = |part| format!("processor\t: 0\nCPU implementer\t: 0x41\nCPU part\t: {part}\n\n");
        let info = core("0xd05").repeat(4) + &core("0xd41").repeat(4);
        assert_eq!(cpu_model_from(&info, "Qualcomm\n", "SM7435\n").unwrap(), "Qualcomm SM7435 · 4× A78 + 4× A55");
        assert_eq!(cpu_model_from(&info, "", "").unwrap(), "4× A78 + 4× A55");
        assert_eq!(cpu_model_from("model name\t: Some CPU\n", "", "").unwrap(), "Some CPU");
        assert_eq!(cpu_model_from("", "", ""), None);
    }
}
