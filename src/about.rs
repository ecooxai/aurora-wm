//! Session identity for About. The X protocol reply belongs to the live connection.
//! Only a directly connected local X server can supply a verifiable executable path.
use std::{fs, os::unix::ffi::OsStrExt, path::Path, time::Duration};

pub(crate) struct Session {
    pub(crate) wm_path: String,
    pub(crate) wm_args: String,
    pub(crate) server_name: String,
    pub(crate) server_version: String,
    pub(crate) server_version_full: String,
    pub(crate) server_path: String,
    pub(crate) server_args: String,
    pub(crate) server_path_from_launch: bool,
}

fn short_version(vendor: &str, release: u32) -> String {
    let lower = vendor.trim().to_ascii_lowercase();
    let xorg = lower.contains("x.org");
    let series = release / 100_000 % 100;
    if release / 10_000_000 == 1 && (lower.contains("xlibre") || (xorg && series >= 21)) {
        // XLibre and X.Org's year-numbered series retain a leading 1 in the
        // wire release. The remaining fields are the product's major/minor/patch.
        format!("{series}.{}.{}", release / 1_000 % 100, release % 1_000)
    } else if xorg && release >= 10_000_000 {
        let mut v = format!("{}.{}.{}", release / 10_000_000, release / 100_000 % 100, release / 1_000 % 100);
        if release % 1_000 != 0 { v.push_str(&format!(".{}", release % 1_000)); }
        v
    } else {
        release.to_string()
    }
}

fn full_version(vendor: &str, release: u32) -> String {
    let name = vendor.trim();
    let lower = name.to_ascii_lowercase();
    let xorg = lower.contains("x.org");
    let series = release / 100_000 % 100;
    if release / 10_000_000 == 1 && (lower.contains("xlibre") || (xorg && series >= 21)) {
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

fn server_software_name(vendor: &str, binary_name: Option<&str>) -> String {
    let name = vendor.trim();
    let lower = name.to_ascii_lowercase();
    if lower.contains("xlibre") {
        return "XLibre".into();
    }
    if let Some(bin) = binary_name {
        match bin {
            "XLibre" | "Xlibre" => return "XLibre".into(),
            "Xephyr" | "Xvfb" | "Xwayland" | "Xvnc" | "Xtigervnc" | "Xnest" | "Xmir" => return bin.into(),
            "Xorg" | "Xorg.bin" | "X" => {
                if lower.contains("x.org") { return "X.Org".into(); }
                if !name.is_empty() { return name.into(); }
                return "Xorg".into();
            }
            _ => {}
        }
    }
    if lower.contains("x.org") {
        "X.Org".into()
    } else if !name.is_empty() {
        name.into()
    } else {
        "X11".into()
    }
}

fn parse_cmdline(bytes: &[u8]) -> (Option<&[u8]>, Vec<&[u8]>) {
    let trimmed = bytes.strip_suffix(&[0]).unwrap_or(bytes);
    if trimmed.is_empty() {
        return (None, Vec::new());
    }
    let mut parts = trimmed.split(|&b| b == 0);
    let argv0 = parts.next();
    let args = parts.collect();
    (argv0, args)
}

fn format_args<I, S>(args: I) -> String
where
    I: IntoIterator<Item = S>,
    S: AsRef<[u8]>,
{
    let mut out = String::new();
    for raw in args {
        let text = String::from_utf8_lossy(raw.as_ref());
        if !out.is_empty() {
            out.push(' ');
        }
        if text.is_empty() || text.chars().any(char::is_whitespace) {
            out.push('\'');
            out.push_str(&text.replace('\'', "'\\''"));
            out.push('\'');
        } else {
            out.push_str(&text);
        }
    }
    out
}

fn server_process(pid: Option<i32>, vendor: &str) -> (String, String, String, bool) {
    let Some(pid) = pid else {
        return (server_software_name(vendor, None), "Unavailable over this X transport".into(), String::new(), false);
    };
    let proc = Path::new("/proc").join(pid.to_string());
    let link = fs::read_link(proc.join("exe")).ok();
    let comm = fs::read_to_string(proc.join("comm")).unwrap_or_default();
    let comm_name = comm.trim();
    let link_name = link.as_deref().and_then(Path::file_name).and_then(|n| n.to_str());
    if !server_binary(comm_name) && !link_name.is_some_and(server_binary) {
        return (server_software_name(vendor, None), "Unavailable through this X connection peer".into(), String::new(), false);
    }
    let cmdline_bytes = fs::read(proc.join("cmdline")).ok();
    let (argv0, argv_rest) = cmdline_bytes.as_deref().map(parse_cmdline).unwrap_or((None, Vec::new()));
    let args = format_args(argv_rest);
    let bin_name = link_name
        .filter(|n| server_binary(n))
        .or_else(|| server_binary(comm_name).then_some(comm_name));
    let name = server_software_name(vendor, bin_name);
    if let Some(path) = link {
        return (name, path.to_string_lossy().into_owned(), args, false);
    }
    // Hardened procfs may conceal /exe from normal users. Identify the path as
    // the launch argument and never infer a binary by looking elsewhere on PATH.
    if let Some(arg) = argv0 {
        let path = Path::new(std::ffi::OsStr::from_bytes(arg));
        let launch_name = path.file_name().and_then(|n| n.to_str());
        if path.is_absolute() && launch_name.is_some_and(server_binary) {
            return (server_software_name(vendor, launch_name.or(bin_name)), path.display().to_string(), args, true);
        }
    }
    (name, "Unavailable to this user".into(), args, false)
}

pub(crate) fn read(pid: Option<i32>, vendor: &str, release: u32) -> Session {
    let wm_path = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "Unavailable".into());
    let wm_args_vec: Vec<Vec<u8>> = std::env::args_os()
        .skip(1)
        .map(|a| a.as_bytes().to_vec())
        .collect();
    let wm_args = format_args(&wm_args_vec);
    let (server_name, server_path, server_args, server_path_from_launch) = server_process(pid, vendor);
    Session {
        wm_path,
        wm_args,
        server_name,
        server_version: short_version(vendor, release),
        server_version_full: full_version(vendor, release),
        server_path,
        server_args,
        server_path_from_launch,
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
        assert_eq!(short_version("The X.Org Foundation", 12101023), "21.1.23");
        assert_eq!(full_version("The X.Org Foundation", 12101023), "The X.Org Foundation 21.1.23 · release 12101023");
        assert_eq!(short_version("The X.Org Foundation", 12014000), "1.20.14");
        assert_eq!(full_version("The X.Org Foundation", 12014000), "The X.Org Foundation 1.20.14 · release 12014000");
        assert_eq!(short_version("XLibre", 12501011), "25.1.11");
        assert_eq!(full_version("XLibre", 12501011), "XLibre 25.1.11 · release 12501011");
        assert_eq!(short_version("XLibre", 12501000), "25.1.0");
        assert_eq!(full_version("XLibre", 12501000), "XLibre 25.1.0 · release 12501000");
        assert_eq!(short_version("Other", 12101016), "12101016");
        assert_eq!(full_version("Other", 12101016), "Other · release 12101016");
        assert!(server_process(None, "The X.Org Foundation").1.contains("transport"));
    }

    #[test]
    fn software_name_prefers_xlibre_and_nested_server_names() {
        assert_eq!(server_software_name("The X.Org Foundation", Some("Xorg")), "X.Org");
        assert_eq!(server_software_name("The X.Org Foundation", Some("Xephyr")), "Xephyr");
        assert_eq!(server_software_name("The X.Org Foundation", Some("Xvfb")), "Xvfb");
        assert_eq!(server_software_name("XLibre", Some("Xorg")), "XLibre");
        assert_eq!(server_software_name("The X.Org Foundation", None), "X.Org");
        assert_eq!(server_software_name("", None), "X11");
    }

    #[test]
    fn cmdline_parses_and_quotes_parameters_with_spaces() {
        let raw = b"/usr/bin/Xephyr\0:100\0-screen\01200x900x24\0-title\0Embedded X100\0";
        let (argv0, rest) = parse_cmdline(raw);
        assert_eq!(argv0, Some(b"/usr/bin/Xephyr".as_slice()));
        assert_eq!(format_args(rest), ":100 -screen 1200x900x24 -title 'Embedded X100'");
        assert_eq!(parse_cmdline(b""), (None, Vec::new()));
    }

    #[test]
    fn uptime_preserves_elapsed_days_and_hours() {
        assert_eq!(elapsed_label(Duration::from_secs(90_060)), "1d 1h 01m");
    }
}
