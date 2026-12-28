//! GPU samples are collected by the single Power/About worker.
use crate::model::{ClockRate, GpuLoad, GpuUsage};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

fn field(path: &Path, key: &str) -> Option<String> {
    fs::read_to_string(path.join(key)).ok().map(|s| s.trim().to_owned())
}

fn nodes(drm: &Path, pci: &Path) -> BTreeMap<PathBuf, String> {
    let mut devices = BTreeMap::new();
    for entry in fs::read_dir(drm).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let number = name.strip_prefix("card").or_else(|| name.strip_prefix("renderD"));
        if !number.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) { continue; }
        let Ok(device) = entry.path().join("device").canonicalize() else { continue; };
        let driver = device.join("driver").read_link().ok()
            .and_then(|p| p.file_name().map(|s| s.to_string_lossy().into_owned())).unwrap_or_default();
        if driver.contains("display") || driver.contains("adbe") || driver.contains("adp")
            || matches!(driver.as_str(), "simple-framebuffer" | "vkms" | "vgem") { continue; }
        devices.entry(device).or_insert(driver);
    }
    // A discrete adapter may lack a DRM node when its driver is absent or uses a vendor interface.
    for entry in fs::read_dir(pci).into_iter().flatten().flatten() {
        let path = entry.path();
        if !field(&path, "class").is_some_and(|c| c.starts_with("0x03")) { continue; }
        if let Ok(device) = path.canonicalize() {
            devices.entry(device).or_default();
        }
    }
    devices
}

// Cache only models that have actually appeared. pci.ids is a local text database.
fn pci_model(vendor: &str, device: &str) -> String {
    use std::sync::Mutex;
    static NAMES: OnceLock<Mutex<HashMap<(String, String), String>>> = OnceLock::new();
    let key = (vendor.trim_start_matches("0x").to_owned(), device.trim_start_matches("0x").to_owned());
    let mut names = NAMES.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    names.entry(key.clone()).or_insert_with(|| {
        if let Some(file) = ["/usr/share/hwdata/pci.ids", "/usr/share/misc/pci.ids", "/usr/share/pci.ids"]
            .iter().find_map(|p| fs::File::open(p).ok()) {
            let mut matching = false;
            for line in BufReader::new(file).lines().map_while(Result::ok) {
                if line.starts_with('#') || line.trim().is_empty() || line.starts_with("\t\t") { continue; }
                let Some((id, name)) = line.trim().split_once(char::is_whitespace) else { continue; };
                if !line.starts_with('\t') {
                    if matching { break; }
                    matching = id == key.0;
                } else if matching && id == key.1 {
                    let raw = name.trim();
                    return raw.rsplit_once('[').and_then(|(_, n)| n.strip_suffix(']')).unwrap_or(raw).to_owned();
                }
            }
        }
        key.1.clone()
    }).clone()
}

fn device_name(dev: &Path, driver: &str, vendor: &str) -> String {
    let brand = match (vendor, driver) {
        ("0x8086", _) => "Intel", ("0x10de", _) => "NVIDIA", ("0x1002", _) => "AMD",
        (_, "powervr") => "PowerVR", (_, "asahi") => "Apple AGX", (_, "") => "GPU", _ => driver,
    };
    let slot = dev.file_name().unwrap_or_default().to_string_lossy();
    let model = field(dev, "device").map(|d| pci_model(vendor, &d)).unwrap_or_default();
    if model.is_empty() { format!("{brand} · {slot}") } else { format!("{brand} {model} · {slot}") }
}

fn clock_mhz(file: &Path, units_per_mhz: u64) -> Option<u32> {
    let raw = fs::read_to_string(file).ok()?.trim().parse::<u64>().ok()?;
    u32::try_from(raw / units_per_mhz).ok()
}

fn driver_clock_mhz(dev: &Path, vendor: &str) -> Option<u32> {
    if vendor == "0x8086" {
        // Xe exposes the primary graphics GT on tile0. i915 puts its GT on the DRM card.
        if let Some(mhz) = clock_mhz(&dev.join("tile0/gt0/freq0/act_freq"), 1) { return Some(mhz); }
        for node in fs::read_dir(dev.join("drm")).into_iter().flatten().flatten() {
            let name = node.file_name();
            let Some(index) = name.as_encoded_bytes().strip_prefix(b"card") else { continue; };
            if index.is_empty() || !index.iter().all(u8::is_ascii_digit) { continue; }
            for key in ["gt/gt0/rps_act_freq_mhz", "gt_act_freq_mhz"] {
                if let Some(mhz) = clock_mhz(&node.path().join(key), 1) { return Some(mhz); }
            }
        }
    }
    if vendor == "0x1002" {
        // The amdgpu hwmon ABI defines freq1_input as the graphics clock in Hz.
        for node in fs::read_dir(dev.join("hwmon")).into_iter().flatten().flatten() {
            if let Some(mhz) = clock_mhz(&node.path().join("freq1_input"), 1_000_000) { return Some(mhz); }
        }
        if let Some(levels) = field(dev, "pp_dpm_sclk") {
            for line in levels.lines().filter(|line| line.trim_end().ends_with('*')) {
                let Some((_, level)) = line.split_once(':') else { continue; };
                let current = level.trim_end_matches(|c: char| c == '*' || c.is_whitespace()).trim().to_ascii_lowercase();
                if let Some(mhz) = current.strip_suffix("mhz").and_then(|v| v.trim().parse().ok()) {
                    return Some(mhz);
                }
            }
        }
    }
    // The generic devfreq cur_freq ABI may return the governor's target on an
    // unrecognized driver, even when there is no hardware frequency reading.
    None
}

fn apple_selected_clock(dev: &Path, driver: &str) -> Option<ClockRate> {
    if driver != "powervr" { return None; }
    let compatible = fs::read(dev.join("of_node/compatible")).ok()?;
    if !compatible.split(|&b| b == 0).any(|name| name == b"apple,t8010-gpu") { return None; }
    // This PowerVR driver reports the last selected OPP, including while asleep.
    // Reading the cached devfreq attribute doesn't resume the physical device.
    let node = dev.join("devfreq").join(dev.file_name()?);
    clock_mhz(&node.join("cur_freq"), 1_000_000).filter(|&mhz| mhz > 0).map(ClockRate::Selected)
}

fn append_vram(dev: &Path, name: &mut String) {
    let bytes = |key| field(dev, key).and_then(|s| s.parse::<u64>().ok());
    if let (Some(used), Some(total)) = (bytes("mem_info_vram_used"), bytes("mem_info_vram_total")) {
        name.push_str(&format!(" · VRAM {} / {}", crate::system::format_gb(used / 1024), crate::system::format_gb(total / 1024)));
    }
}

fn percent(s: &str) -> Option<f32> {
    s.trim().parse::<f32>().ok().filter(|p| (0.0..=100.0).contains(p))
}

#[derive(PartialEq, Eq, Hash)]
struct Client {
    slot: String,
    id: String,
}

struct Counters {
    client: Client,
    engines: HashMap<String, (u64, u64)>, // cumulative ns and number of engines of this class
}

fn counters(info: &str) -> Option<Counters> {
    let mut engine_ns = HashMap::new();
    let mut capacity = HashMap::new();
    let mut slot = None;
    let mut id = None;
    for line in info.lines() {
        let Some((key, value)) = line.split_once(':') else { continue; };
        let value = value.trim();
        match key {
            "drm-pdev" => slot = Some(value.to_owned()),
            "drm-client-id" => id = Some(value.parse::<u64>().ok()?.to_string()),
            _ => {
                if let Some(engine) = key.strip_prefix("drm-engine-capacity-") {
                    if let Ok(n) = value.parse::<u64>() { capacity.insert(engine, n.max(1)); }
                } else if let Some(engine) = key.strip_prefix("drm-engine-") {
                    if let Some(ns) = value.strip_suffix(" ns").and_then(|n| n.parse::<u64>().ok()) {
                        engine_ns.insert(engine, ns);
                    }
                }
            }
        }
    }
    if engine_ns.is_empty() { return None; }
    let engines = engine_ns.into_iter().map(|(name, ns)| (name.to_owned(), (ns, *capacity.get(name).unwrap_or(&1)))).collect();
    Some(Counters { client: Client { slot: slot?, id: id? }, engines })
}

struct Sample {
    file: PathBuf,
    start: Instant,
    before: Counters,
}

fn visible_clients(slots: &HashSet<String>) -> Vec<Sample> {
    let end = Instant::now() + Duration::from_millis(80);
    let uid = unsafe { libc::geteuid() };
    let mut seen = HashSet::new();
    let mut samples = Vec::new();
    for process in fs::read_dir("/proc").into_iter().flatten().flatten() {
        if Instant::now() >= end { break; }
        if !process.file_name().as_encoded_bytes().iter().all(u8::is_ascii_digit)
            || !process.metadata().is_ok_and(|m| m.uid() == uid) { continue; }
        let dir = process.path();
        for fd in fs::read_dir(dir.join("fd")).into_iter().flatten().flatten() {
            if Instant::now() >= end || samples.len() >= 128 { return samples; }
            if !fs::read_link(fd.path()).is_ok_and(|p| p.starts_with("/dev/dri")) { continue; }
            let file = dir.join("fdinfo").join(fd.file_name());
            let start = Instant::now();
            let Some(before) = fs::read_to_string(&file).ok().and_then(|s| counters(&s)) else { continue; };
            if slots.contains(&before.client.slot) && seen.insert((before.client.slot.clone(), before.client.id.clone())) {
                samples.push(Sample { file, start, before });
            }
        }
    }
    samples
}

fn visible_load(slots: HashSet<String>) -> HashMap<String, f32> {
    let samples = visible_clients(&slots);
    if samples.is_empty() { return HashMap::new(); }
    std::thread::sleep(Duration::from_millis(160));
    let mut sums = HashMap::new();
    for sample in samples {
        let Some(after) = fs::read_to_string(sample.file).ok().and_then(|s| counters(&s)) else { continue; };
        if after.client != sample.before.client { continue; }
        let elapsed = sample.start.elapsed().as_secs_f64() * 1e9;
        for (name, (current, capacity)) in after.engines {
            let Some(&(previous, previous_capacity)) = sample.before.engines.get(&name) else { continue; };
            if previous_capacity != capacity { continue; }
            if let Some(delta) = current.checked_sub(previous) {
                *sums.entry((after.client.slot.clone(), name)).or_insert(0.0) += delta as f64 * 100.0 / (elapsed * capacity as f64);
            }
        }
    }
    let mut loads = HashMap::new();
    for ((slot, _engine), busy) in sums {
        let entry = loads.entry(slot).or_insert(0.0_f32);
        *entry = entry.max(busy.min(100.0) as f32);
    }
    loads
}

/// Qualcomm's own driver, on Android phones, has no DRM node. Android shows apps
/// the model but not the load or the clock.
fn adreno(dir: &Path, temp: Option<f32>) -> Option<GpuUsage> {
    let mut name = adreno_name(&field(dir, "gpu_model").filter(|m| !m.is_empty())?);
    if let Some(temp) = temp { name.push_str(&format!(" · {temp:.0} °C")); }
    let load = field(dir, "gpu_busy_percentage").and_then(|s| percent(s.trim_end_matches('%')));
    Some(GpuUsage {
        name,
        clock_mhz: clock_mhz(&dir.join("gpuclk"), 1_000_000).filter(|&mhz| mhz > 0).map(ClockRate::Selected),
        load: load.map_or(GpuLoad::Unavailable, GpuLoad::Percent),
    })
}

/// "Adreno710v1" is the Adreno 710 in its first version.
fn adreno_name(model: &str) -> String {
    match model.strip_prefix("Adreno") {
        Some(rest) => format!("Qualcomm Adreno {}", rest.trim_start().split('v').next().unwrap_or_default()),
        None => format!("Qualcomm {model}"),
    }
}

fn nvidia_fields(csv: &str) -> (Option<f32>, Option<u32>) {
    let Some((usage, graphics_clock)) = csv.trim().split_once(',') else { return (None, None); };
    (percent(usage), graphics_clock.trim().parse().ok())
}

pub(crate) fn read_gpu_usage() -> Vec<GpuUsage> {
    let devices = nodes(Path::new("/sys/class/drm"), Path::new("/sys/bus/pci/devices"));
    let nvidia_awake = devices.keys().filter(|dev| field(dev, "vendor").as_deref() == Some("0x10de"))
        .all(|dev| matches!(field(dev, "power/runtime_status").as_deref(), Some("active" | "unsupported")));
    let mut rows = Vec::new();
    let mut missing = HashMap::new();
    let deadline = Instant::now() + Duration::from_millis(1500);
    for (dev, driver) in devices {
        let slot = dev.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let vendor = field(&dev, "vendor").unwrap_or_default();
        let mut name = device_name(&dev, &driver, &vendor);
        let state = field(&dev, "power/runtime_status");
        let awake = matches!(state.as_deref(), Some("active" | "unsupported"));
        let mut clock_mhz = apple_selected_clock(&dev, &driver);
        let load = if matches!(state.as_deref(), Some("suspended" | "suspending" | "resuming")) {
            if state.as_deref() == Some("suspended") { GpuLoad::Sleeping } else { GpuLoad::Unavailable }
        } else {
            if awake {
                clock_mhz = clock_mhz.or_else(|| driver_clock_mhz(&dev, &vendor).map(ClockRate::Observed));
                append_vram(&dev, &mut name);
            }
            let mut busy = field(&dev, "gpu_busy_percent").and_then(|s| percent(&s));
            let left = deadline.saturating_duration_since(Instant::now());
            if vendor == "0x10de" && awake && nvidia_awake && (busy.is_none() || clock_mhz.is_none())
                && left > Duration::from_millis(50) {
                // One bounded invocation for both fields. A supported reading survives N/A in its peer.
                if let Ok(output) = crate::procutil::bounded_output(std::process::Command::new("nvidia-smi")
                    .args(["-i", &slot, "--query-gpu=utilization.gpu,clocks.current.graphics", "--format=csv,noheader,nounits"]),
                    "NVIDIA telemetry", left) {
                    if output.status.success() {
                        let (usage, graphics_clock) = nvidia_fields(&String::from_utf8_lossy(&output.stdout));
                        busy = busy.or(usage);
                        clock_mhz = clock_mhz.or(graphics_clock.map(ClockRate::Observed));
                    }
                }
            }
            if let Some(p) = busy { GpuLoad::Percent(p) }
            else {
                if !vendor.is_empty() { missing.insert(slot, rows.len()); }
                GpuLoad::Unavailable
            }
        };
        rows.push(GpuUsage { name, clock_mhz, load });
    }
    rows.extend(adreno(Path::new("/sys/class/kgsl/kgsl-3d0"), crate::system::sensor_temp(&["gpu"])));
    if !missing.is_empty() {
        for (slot, busy) in visible_load(missing.keys().cloned().collect()) {
            if let Some(&index) = missing.get(&slot) { rows[index].load = GpuLoad::VisibleEngines(busy); }
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cards_and_render_nodes_share_one_identity_and_pci_only_devices_survive() {
        use std::os::unix::fs::symlink;
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("aurora-gpu-{}-{stamp}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let pci = root.join("pci");
        let drm = root.join("drm");
        for (slot, class) in [("0000:00:02.0", "0x030000"), ("0000:01:00.0", "0x030200"), ("0000:00:1f.3", "0x040300")] {
            let dev = pci.join(slot);
            fs::create_dir_all(&dev).unwrap();
            fs::write(dev.join("class"), class).unwrap();
        }
        for node in ["card1", "renderD128", "card1-eDP-1"] {
            let dir = drm.join(node);
            fs::create_dir_all(&dir).unwrap();
            symlink(pci.join("0000:00:02.0"), dir.join("device")).unwrap();
        }
        let result = nodes(&drm, &pci);
        assert_eq!(result.len(), 2);
        assert!(result.contains_key(&pci.join("0000:01:00.0")));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn adreno_without_permission_still_has_its_name() {
        let root = std::env::temp_dir().join(format!("aurora-kgsl-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        assert!(adreno(&root, None).is_none());
        fs::write(root.join("gpu_model"), "Adreno710v1\n").unwrap();
        let gpu = adreno(&root, Some(26.1)).unwrap();
        assert_eq!((gpu.name.as_str(), gpu.status().as_str()), ("Qualcomm Adreno 710 · 26 °C", "Unavailable"));
        fs::write(root.join("gpu_busy_percentage"), "12 %\n").unwrap();
        fs::write(root.join("gpuclk"), "550000000\n").unwrap();
        assert_eq!(adreno(&root, None).unwrap().status(), "Set 550 MHz  12%");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn graphics_clocks_use_current_device_sources_and_their_own_units() {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("aurora-clocks-{}-{stamp}", std::process::id()));
        let write = |key: &str, value: &str| {
            let path = root.join(key);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, value).unwrap();
        };
        write("drm/card1/gt/gt0/rps_cur_freq_mhz", "1300");
        assert_eq!(driver_clock_mhz(&root, "0x8086"), None);
        write("drm/card1/gt_act_freq_mhz", "300");
        assert_eq!(driver_clock_mhz(&root, "0x8086"), Some(300));
        write("drm/card1/gt/gt0/rps_act_freq_mhz", "0");
        assert_eq!(driver_clock_mhz(&root, "0x8086"), Some(0));
        write("tile0/gt0/freq0/act_freq", "755");
        assert_eq!(driver_clock_mhz(&root, "0x8086"), Some(755));
        write("pp_dpm_sclk", "0: 400Mhz *\n1: 1600Mhz");
        assert_eq!(driver_clock_mhz(&root, "0x1002"), Some(400));
        write("hwmon/hwmon7/freq1_input", "1200000000");
        assert_eq!(driver_clock_mhz(&root, "0x1002"), Some(1200));
        write("devfreq/gpu/cur_freq", "600000000");
        assert_eq!(driver_clock_mhz(&root, ""), None);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn apple_gpu_uses_its_own_selected_rate_even_while_asleep() {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("aurora-apple-gpu-{}-{stamp}", std::process::id()));
        let dev = root.join("201000000.gpu");
        let node = dev.join("devfreq/201000000.gpu");
        fs::create_dir_all(&node).unwrap();
        fs::create_dir_all(dev.join("of_node")).unwrap();
        fs::write(dev.join("of_node/compatible"), b"apple,t8010-gpu\0").unwrap();
        fs::write(node.join("max_freq"), "900000000").unwrap();
        fs::write(node.join("target_freq"), "600000000").unwrap();
        assert_eq!(apple_selected_clock(&dev, "powervr"), None);
        fs::write(node.join("cur_freq"), "378000000").unwrap();
        let clock = apple_selected_clock(&dev, "powervr");
        assert_eq!(clock, Some(ClockRate::Selected(378)));
        let sleeping = GpuUsage { name: "PowerVR".into(), clock_mhz: clock, load: GpuLoad::Sleeping };
        assert_eq!(sleeping.status(), "Set 378 MHz  Sleeping");
        assert_eq!(apple_selected_clock(&dev, "other"), None);
        fs::write(dev.join("of_node/compatible"), b"other,soc-gpu\0").unwrap();
        assert_eq!(apple_selected_clock(&dev, "powervr"), None);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn idle_and_independently_missing_fields_keep_their_meaning() {
        assert_eq!(nvidia_fields("0, 135\n"), (Some(0.0), Some(135)));
        assert_eq!(nvidia_fields("N/A, 2100"), (None, Some(2100)));
        assert_eq!(nvidia_fields("37, [Not Supported]"), (Some(37.0), None));
        let idle = GpuUsage { name: "Intel".into(), clock_mhz: Some(ClockRate::Observed(300)), load: GpuLoad::VisibleEngines(0.0) };
        assert_eq!(idle.kind_label(), "GPU*");
        assert_eq!(idle.status(), "300 MHz  0%");
        assert_eq!(GpuUsage { clock_mhz: None, load: GpuLoad::Sleeping, ..idle.clone() }.status(), "Sleeping");
        assert_eq!(GpuUsage { clock_mhz: Some(ClockRate::Observed(2100)), load: GpuLoad::Unavailable, ..idle }.status(), "2100 MHz  Unavailable");
    }

    #[test]
    fn visible_gpu_sample_is_per_pci_client_and_uses_real_time_counters() {
        let sample = counters("drm-pdev: 0000:00:02.0\ndrm-client-id: 4\ndrm-engine-render: 120 ns\ndrm-engine-capacity-render: 2\n").unwrap();
        assert_eq!(sample.client.slot, "0000:00:02.0");
        assert_eq!(sample.engines["render"], (120, 2));
        assert!(counters("drm-client-id: 4\ndrm-engine-render: 123 ns").is_none());
        assert!(counters("drm-pdev: slot\ndrm-client-id: 4\ndrm-engine-render: 123 MHz").is_none());
        for invalid in ["N/A", "NaN", "-1", "120"] { assert!(percent(invalid).is_none()); }
        assert_eq!(percent("0"), Some(0.0));
    }
}
