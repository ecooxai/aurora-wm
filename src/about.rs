//! Session identity for About. The X protocol reply belongs to the live connection.
//! Only a directly connected local X server can supply a verifiable executable path.
use std::{fs, path::Path, time::Duration};

pub(crate) struct Session {
    pub(crate) wm_path: String,
    pub(crate) server_version: String,
    pub(crate) server_path: String,
}

fn version(vendor: &str, release: u32) -> String {
    let name = vendor.trim();
    let lower = name.to_ascii_lowercase();
    let xorg = lower.contains("x.org");
    let series = release / 100_000 % 100;
    if release / 10_000_000 == 1 && (lower.contains("xlibre") || (xorg && series >= 21)) {
        // XLibre and X.Org's year-numbered series retain a leading 1 in the
        // wire release. The remaining fields are the product's major/minor/patch.
        format!("{name} {series}.{}.{} · release {release}", release / 1_000 % 100, release % 1_000)
    } else if xorg && release >= 10_000_000 {
        let mut v = format!("{}.{}.{}", release / 10_000_000, release / 100_000 % 100, release / 1_000 % 100);
        if release % 1_000 != 0 { v.push_str(&format!(".{}", release % 1_000)); }
        format!("{name} {v} · release {release}")
    } else if name.is_empty() {
        format!("X11 vendor release {release}")
    } else {
        format!("{name} · release {release}")
    }
}

fn server_binary(name: &str) -> bool {
    matches!(name, "X" | "Xorg" | "Xorg.bin" | "XLibre" | "Xlibre" | "Xvfb" | "Xephyr" | "Xnest" | "Xwayland" | "Xvnc" | "Xtigervnc" | "Xmir")
}

fn server_path(pid: Option<i32>) -> String {
    let Some(pid) = pid else { return "Unavailable over this X transport".into(); };
    let proc = Path::new("/proc").join(pid.to_string());
    let link = fs::read_link(proc.join("exe")).ok();
    let comm = fs::read_to_string(proc.join("comm")).unwrap_or_default();
    if !server_binary(comm.trim()) && !link.as_deref().and_then(Path::file_name)
        .and_then(|n| n.to_str()).is_some_and(server_binary) {
        return "Unavailable through this X connection peer".into();
    }
    if let Some(path) = link { return path.to_string_lossy().into_owned(); }
    // Hardened procfs may conceal /exe from normal users. Identify the path as
    // the launch argument and never infer a binary by looking elsewhere on PATH.
    if let Ok(bytes) = fs::read(proc.join("cmdline")) {
        use std::os::unix::ffi::OsStrExt;
        let arg = bytes.split(|&b| b == 0).next().unwrap_or_default();
        let path = Path::new(std::ffi::OsStr::from_bytes(arg));
        if path.is_absolute() && path.file_name().and_then(|n| n.to_str()).is_some_and(server_binary) {
            return format!("{} (launch path)", path.display());
        }
    }
    "Unavailable to this user".into()
}

pub(crate) fn read(pid: Option<i32>, vendor: &str, release: u32) -> Session {
    Session {
        wm_path: std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "Unavailable".into()),
        server_version: version(vendor, release),
        server_path: server_path(pid),
    }
}

fn elapsed_label(elapsed: Duration) -> String {
    let minutes = elapsed.as_secs() / 60;
    if minutes >= 1440 { format!("{}d {}h {:02}m", minutes / 1440, minutes / 60 % 24, minutes % 60) }
    else { format!("{}h {:02}m", minutes / 60, minutes % 60) }
}

pub(crate) fn uptime() -> String {
    let mut ts = unsafe { std::mem::zeroed::<libc::timespec>() };
    if unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut ts) } == 0 && ts.tv_sec >= 0 {
        elapsed_label(Duration::from_secs(ts.tv_sec as u64))
    } else { "Unavailable".into() }
}

pub(crate) fn date() -> String {
    let now = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    let offset = now.offset().whole_minutes();
    let tz = if offset == 0 { "UTC".into() } else {
        format!("UTC{}{:02}:{:02}", if offset > 0 { "+" } else { "-" }, offset.abs() / 60, offset.abs() % 60)
    };
    format!("{} · {:02}:{:02} {tz}", now.date(), now.hour(), now.minute())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn xorg_release_numbers_are_vendor_specific() {
        assert_eq!(version("The X.Org Foundation", 12101023), "The X.Org Foundation 21.1.23 · release 12101023");
        assert_eq!(version("The X.Org Foundation", 12014000), "The X.Org Foundation 1.20.14 · release 12014000");
        assert_eq!(version("XLibre", 12501011), "XLibre 25.1.11 · release 12501011");
        assert_eq!(version("XLibre", 12501000), "XLibre 25.1.0 · release 12501000");
        assert_eq!(version("Other", 12101016), "Other · release 12101016");
        assert!(server_path(None).contains("transport"));
    }
    #[test]
    fn uptime_preserves_elapsed_days_and_hours() {
        assert_eq!(elapsed_label(Duration::from_secs(90_060)), "1d 1h 01m");
    }
}
