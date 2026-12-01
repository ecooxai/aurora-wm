//! GPU samples are collected by the single Power/About worker.
use crate::model::{GpuLoad, GpuUsage};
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

fn memory_clock(dev: &Path, name: &mut String) {
    if let Some(hz) = fs::read_dir(dev.join("devfreq")).into_iter().flatten().flatten()
        .find_map(|d| field(&d.path(), "cur_freq").and_then(|v| v.parse::<u64>().ok())) {
        name.push_str(&format!(" · {} MHz", hz / 1_000_000));
    }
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
        let load = if matches!(state.as_deref(), Some("suspended" | "suspending" | "resuming")) {
            if state.as_deref() == Some("suspended") { GpuLoad::Sleeping } else { GpuLoad::Unavailable }
        } else if let Some(p) = field(&dev, "gpu_busy_percent").and_then(|s| percent(&s)) {
            GpuLoad::Percent(p)
        } else {
            let left = deadline.saturating_duration_since(Instant::now());
            let nvidia = if vendor == "0x10de" && nvidia_awake && left > Duration::from_millis(50) {
                crate::procutil::bounded_output(std::process::Command::new("nvidia-smi")
                    .args(["-i", &slot, "--query-gpu=utilization.gpu", "--format=csv,noheader,nounits"]), "NVIDIA utilization", left)
                    .ok().filter(|o| o.status.success()).and_then(|o| percent(&String::from_utf8_lossy(&o.stdout)))
            } else { None };
            if let Some(p) = nvidia { GpuLoad::Percent(p) }
            else {
                if !vendor.is_empty() { missing.insert(slot, rows.len()); }
                GpuLoad::Unavailable
            }
        };
        if matches!(state.as_deref(), Some("active" | "unsupported")) { memory_clock(&dev, &mut name); }
        rows.push(GpuUsage { name, load });
    }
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
