//! Bind panel power writes to the foreground local Xorg seat and its lit DRM connector.
use crate::model::Aurora;
use std::{ffi::CString, fs, io::{self, Write}, mem, os::{fd::AsRawFd, unix::ffi::OsStrExt}, path::{Path, PathBuf}};
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt};

#[derive(Clone, Debug)]
pub(crate) struct PanelSeat {
    vt: u32,
    server: libc::pid_t,
}

pub(crate) fn internal(name: &str) -> bool {
    ["eDP", "LVDS", "DSI"].iter().any(|prefix| name.starts_with(prefix))
}

impl PanelSeat {
    pub(crate) fn discover(wm: &Aurora) -> Option<Self> {
        let mut peer = libc::ucred { pid: 0, uid: 0, gid: 0 };
        let mut len = mem::size_of_val(&peer) as libc::socklen_t;
        // SO_PEERCRED identifies the actual X server on a Unix socket. A local
        // display name alone is also used by Xvfb, Xephyr and SSH proxies.
        let result = unsafe {
            libc::getsockopt(
                wm.conn.stream().as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED,
                (&mut peer as *mut libc::ucred).cast(), &mut len,
            )
        };
        if result != 0 || peer.pid <= 0 || !xorg(peer.pid) {
            return None;
        }
        let atom = wm.conn.intern_atom(true, b"XFree86_VT").ok()?.reply().ok()?.atom;
        if atom == 0 { return None; }
        let prop = wm.conn.get_property(false, wm.root, atom, AtomEnum::INTEGER, 0, 1)
            .ok()?.reply().ok()?;
        let vt = prop.value32()?.next()?;
        (vt > 0).then_some(Self { vt, server: peer.pid })
    }

    pub(crate) fn backlight(&self, outputs: &[crate::outputs::Output]) -> Option<PathBuf> {
        let active_vt = fs::read_to_string("/sys/class/tty/tty0/active").ok()?;
        if active_vt.trim().strip_prefix("tty")?.parse::<u32>().ok()? != self.vt || !xorg(self.server) {
            return None;
        }
        let mut panels = fs::read_dir("/sys/class/drm").ok()?.flatten().filter_map(|entry| {
            let entry_name = entry.file_name();
            let (card, connector) = entry_name.to_str()?.split_once('-')?;
            if !card.starts_with("card") || !internal(connector)
                || fs::read_to_string(entry.path().join("status")).ok()?.trim() != "connected"
                || fs::read_to_string(entry.path().join("enabled")).ok()?.trim() != "enabled" {
                return None;
            }
            Some((connector.to_owned(), entry.path()))
        });
        let (name, connector) = panels.next()?;
        if panels.next().is_some() || !outputs.iter().any(|o| o.name == name && o.modes.iter().any(|m| m.current)) {
            return None;
        }
        let connector = connector.canonicalize().ok()?;
        let candidates: Vec<_> = fs::read_dir("/sys/class/backlight").ok()?.flatten()
            .filter_map(|e| e.path().canonicalize().ok()).collect();
        bound_backlight(&connector, &candidates, Path::new("/sys/firmware/devicetree/base"))
    }
}

fn dt_strings(path: &Path, field: &str) -> Vec<String> {
    fs::read(path.join(field)).unwrap_or_default().split(|b| *b == 0)
        .filter_map(|part| std::str::from_utf8(part).ok()).map(str::to_owned).collect()
}

fn dt_has(path: &Path, field: &str, value: &str) -> bool {
    dt_strings(path, field).iter().any(|s| s == value)
}

fn bound_backlight(connector: &Path, candidates: &[PathBuf], dt: &Path) -> Option<PathBuf> {
    let mut direct = candidates.iter().filter(|path| {
        (path.starts_with(connector) || path.join("device").canonicalize().is_ok_and(|d| d.starts_with(connector)))
            && read_level(path, "max_brightness").is_some_and(|n| n > 0)
    });
    if let Some(path) = direct.next() {
        return direct.next().is_none().then(|| path.clone());
    }

    // On j71b the display controller and DWI backlight are sibling devices
    // with no firmware link. Match the verified board and both exact OF nodes.
    if candidates.len() != 1 || connector.file_name()?.to_str()?.split_once('-')?.1 != "eDP-1"
        || !dt_has(dt, "model", "Apple iPad 6 (Wi-Fi)") || !dt_has(dt, "compatible", "apple,j71b")
        || !dt_has(dt, "compatible", "apple,t8010") { return None; }
    let controller = dt.join("soc/display-controller@206200000").canonicalize().ok()?;
    let connected_controller = connector.ancestors().find_map(|p| p.join("of_node").canonicalize().ok())?;
    if connected_controller != controller || !dt_has(&controller, "compatible", "apple,t8010-display-pipe")
        || !dt_has(&controller, "compatible", "apple,s8000-display-pipe") { return None; }
    let backlight = &candidates[0];
    let node = backlight.join("device/of_node").canonicalize().ok()?;
    let expected = dt.join("soc/backlight@20e200080").canonicalize().ok()?;
    (node == expected && dt_has(&node, "compatible", "apple,t8010-dwi-bl")
        && dt_has(&node, "compatible", "apple,dwi-bl")
        && read_level(backlight, "max_brightness") == Some(2047)).then(|| backlight.clone())
}

#[derive(Default)]
pub(crate) struct PanelSleep {
    saved: Option<SavedPanel>,
    blanked: bool,
}

struct SavedPanel {
    path: PathBuf,
    raw: u64,
    allow_missing_power: bool,
}

impl PanelSleep {
    pub(crate) fn pending(&self) -> bool { self.saved.is_some() }

    /// Returns true when an external wake lit a panel we previously blanked.
    pub(crate) fn sync(&mut self, asleep: bool, bound: Option<&Path>, percent: u8) -> bool {
        let Some(path) = bound else { return false };
        if self.saved.as_ref().is_some_and(|saved| saved.path.as_path() != path) { return false; }
        if asleep {
            let Some(max) = read_level(path, "max_brightness").filter(|n| *n > 0) else { return false };
            let Some(raw) = read_level(path, "brightness") else { return false };
            if self.blanked {
                let Some(saved) = self.saved.as_mut() else { return false };
                let power = power_state(&path.join("bl_power"), &mut saved.allow_missing_power);
                return raw > 0 && matches!(power, Ok(Some(0) | None));
            }
            if self.saved.is_none() {
                let mut allow_missing_power = true;
                if power_state(&path.join("bl_power"), &mut allow_missing_power).is_err() {
                    return false;
                }
                self.saved = Some(SavedPanel {
                    path: path.to_owned(),
                    raw: if raw > 0 { raw } else { level_for_percent(max, percent) },
                    allow_missing_power,
                });
            }
            let saved = self.saved.as_mut().unwrap();
            if write_verified(path, "brightness", 0) && set_power(path, 4, &mut saved.allow_missing_power) {
                self.blanked = true;
            }
        } else if let Some(saved) = self.saved.as_mut() {
            self.blanked = false;
            if set_power(path, 0, &mut saved.allow_missing_power) && write_verified(path, "brightness", saved.raw) {
                self.saved = None;
            }
        } else if read_level(path, "bl_power").is_some_and(|n| n != 0) {
            // Recover from an independent driver powerdown only if no exact restore is pending.
            let mut allow_missing_power = false;
            if set_power(path, 0, &mut allow_missing_power) && read_level(path, "brightness") == Some(0) {
                if let Some(max) = read_level(path, "max_brightness").filter(|n| *n > 0) {
                    let level = level_for_percent(max, percent);
                    self.saved = Some(SavedPanel { path: path.to_owned(), raw: level, allow_missing_power: false });
                    if write_verified(path, "brightness", level) { self.saved = None; }
                }
            }
        }
        false
    }
}

fn read_value(field: &Path) -> io::Result<u64> {
    fs::read_to_string(field)?.trim().parse()
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn permission_denied(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::PermissionDenied || error.raw_os_error() == Some(libc::EROFS)
}

fn writable(field: &Path) -> io::Result<bool> {
    if fs::metadata(field)?.permissions().readonly() { return Ok(false); }
    let name = CString::new(field.as_os_str().as_bytes())?;
    // The WM runs as the session user. ACLs and group membership can grant
    // access even when the sysfs attributes belong to root.
    if unsafe { libc::faccessat(libc::AT_FDCWD, name.as_ptr(), libc::W_OK, libc::AT_EACCESS) } == 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    if permission_denied(&error) { Ok(false) } else { Err(error) }
}

// Once a power attribute is seen, this saved brightness requires a valid
// power readback through the entire blank/wake cycle.
fn power_state(field: &Path, allow_missing: &mut bool) -> io::Result<Option<u64>> {
    match read_value(field) {
        Err(e) if *allow_missing && e.kind() == io::ErrorKind::NotFound => Ok(None),
        result => {
            *allow_missing = false;
            result.map(Some)
        }
    }
}

fn set_power(path: &Path, requested: u64, allow_missing: &mut bool) -> bool {
    let field = path.join("bl_power");
    let current = match power_state(&field, allow_missing) {
        Ok(Some(level)) => level,
        Ok(None) => return true,
        Err(_) => return false,
    };
    if current == requested { return true; }
    // A read-only but powered panel can blank and wake through brightness.
    // If it is actually powered down, restoration must wait for power-on.
    let brightness_only = current == 0 && requested == 4;
    match writable(&field) {
        Ok(false) => return brightness_only,
        Err(_) => return false,
        Ok(true) => {}
    }
    let written = fs::OpenOptions::new().write(true).truncate(true).open(&field)
        .and_then(|mut file| writeln!(file, "{requested}"));
    match written {
        Ok(()) => read_value(&field).ok() == Some(requested),
        Err(e) => permission_denied(&e) && brightness_only && read_value(&field).ok() == Some(0),
    }
}

pub(crate) fn write_verified(path: &Path, field: &str, value: u64) -> bool {
    match read_level(path, field) {
        Some(actual) if actual == value => true,
        Some(_) => fs::write(path.join(field), format!("{value}\n")).is_ok()
            && read_level(path, field) == Some(value),
        None => false,
    }
}

fn xorg(pid: libc::pid_t) -> bool {
    fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|s| matches!(s.trim(), "Xorg" | "X"))
}

pub(crate) fn read_level(path: &Path, field: &str) -> Option<u64> {
    read_value(&path.join(field)).ok()
}

pub(crate) fn level_for_percent(max: u64, percent: u8) -> u64 {
    let frac = f64::from(percent.clamp(10, 100)) / 100.0;
    ((max as f64 * (0.03 + 0.97 * frac * frac)).round() as u64).clamp(1, max.max(1))
}

pub(crate) fn percent_from_level(path: &Path) -> Option<u8> {
    let max = read_level(path, "max_brightness")?;
    let value = read_level(path, "brightness")?;
    if max == 0 || value == 0 { return None; }
    let frac = (value.min(max) as f64 / max as f64 - 0.03) / 0.97;
    Some((100.0 * frac.max(0.0).sqrt()).round().clamp(10.0, 100.0) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("aurora-panel-{}-{n}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn dir(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::create_dir_all(&path).unwrap();
            path
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    #[test]
    fn wake_retries_only_the_bound_panel_and_restores_exact_raw_value() {
        let tmp = Fixture::new();
        let path = tmp.dir("panel");
        let other = tmp.dir("unrelated");
        for p in [&path, &other] {
            fs::write(p.join("max_brightness"), "2047").unwrap();
            fs::write(p.join("brightness"), "1496").unwrap();
            fs::write(p.join("bl_power"), "0").unwrap();
        }
        let mut sleep = PanelSleep::default();
        sleep.sync(true, None, 85);
        assert!(!sleep.pending());
        assert_eq!(read_level(&path, "brightness"), Some(1496));
        sleep.sync(true, Some(&path), 85);
        assert_eq!(read_level(&path, "brightness"), Some(0));
        sleep.sync(false, None, 85);
        sleep.sync(true, None, 85);
        sleep.sync(false, Some(&other), 85);
        assert!(sleep.pending());
        assert_eq!(read_level(&other, "brightness"), Some(1496));
        // Force the brightness write/readback to fail after power came back.
        fs::remove_file(path.join("brightness")).unwrap();
        sleep.sync(false, Some(&path), 85);
        assert!(sleep.pending());
        assert_eq!(read_level(&path, "bl_power"), Some(0));
        fs::write(path.join("brightness"), "0").unwrap();
        sleep.sync(false, Some(&path), 85);
        assert!(!sleep.pending());
        assert_eq!(read_level(&path, "brightness"), Some(1496));
        fs::write(path.join("brightness"), "1337").unwrap();
        sleep.sync(false, Some(&path), 85);
        assert_eq!(read_level(&path, "brightness"), Some(1337));
    }

    #[test]
    fn read_only_power_blanks_by_brightness_once_and_restores_exact_level() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = Fixture::new();
        let path = tmp.dir("panel");
        let power = path.join("bl_power");
        fs::write(path.join("max_brightness"), "7500").unwrap();
        fs::write(path.join("brightness"), "7355").unwrap();
        fs::write(&power, "0").unwrap();
        fs::set_permissions(&power, fs::Permissions::from_mode(0o444)).unwrap();
        let mut sleep = PanelSleep::default();
        sleep.sync(true, Some(&path), 98);
        assert!(sleep.blanked);
        assert_eq!(read_level(&path, "brightness"), Some(0));
        assert_eq!(read_level(&path, "bl_power"), Some(0));
        // Grant access after blanking: periodic checks must not retry the
        // completed transition or unexpectedly turn power off.
        fs::set_permissions(&power, fs::Permissions::from_mode(0o644)).unwrap();
        for _ in 0..3 { sleep.sync(true, Some(&path), 98); }
        assert_eq!(read_level(&path, "bl_power"), Some(0));
        fs::set_permissions(&power, fs::Permissions::from_mode(0o444)).unwrap();
        sleep.sync(false, Some(&path), 98);
        assert_eq!(read_level(&path, "brightness"), Some(7355));
        assert!(!sleep.pending());
    }

    #[test]
    fn a_panel_without_a_power_attribute_blanks_and_restores() {
        let tmp = Fixture::new();
        let path = tmp.dir("panel");
        fs::write(path.join("max_brightness"), "2047").unwrap();
        fs::write(path.join("brightness"), "1149").unwrap();
        let mut sleep = PanelSleep::default();
        sleep.sync(true, Some(&path), 74);
        assert!(sleep.blanked);
        assert_eq!(read_level(&path, "brightness"), Some(0));
        sleep.sync(false, Some(&path), 74);
        assert_eq!(read_level(&path, "brightness"), Some(1149));
        assert!(!path.join("bl_power").exists());
        assert!(!sleep.pending());
    }

    #[test]
    fn external_wake_requires_positive_raw_and_confirmed_power() {
        let tmp = Fixture::new();
        let path = tmp.dir("panel");
        let power = path.join("bl_power");
        fs::write(path.join("max_brightness"), "7500").unwrap();
        fs::write(path.join("brightness"), "7355").unwrap();
        fs::write(&power, "0").unwrap();
        let mut sleep = PanelSleep::default();
        sleep.sync(true, Some(&path), 98);
        fs::write(path.join("brightness"), "7355").unwrap();
        assert_eq!(read_level(&path, "bl_power"), Some(4));
        assert!(!sleep.sync(true, Some(&path), 98));
        fs::remove_file(&power).unwrap();
        assert!(!sleep.sync(true, Some(&path), 98));
        fs::write(&power, "malformed").unwrap();
        assert!(!sleep.sync(true, Some(&path), 98));
        assert!(sleep.pending());
        fs::write(&power, "0").unwrap();
        assert!(sleep.sync(true, Some(&path), 98));
    }

    #[test]
    fn newly_observed_power_attribute_stays_required_until_restore() {
        let tmp = Fixture::new();
        let path = tmp.dir("panel");
        let power = path.join("bl_power");
        fs::write(path.join("max_brightness"), "2047").unwrap();
        fs::write(path.join("brightness"), "1149").unwrap();
        let mut sleep = PanelSleep::default();
        sleep.sync(true, Some(&path), 74);
        fs::write(path.join("brightness"), "1149").unwrap();
        assert!(sleep.sync(true, Some(&path), 74));
        // Observe the attribute even on a tick with zero brightness.
        fs::write(path.join("brightness"), "0").unwrap();
        fs::write(&power, "0").unwrap();
        assert!(!sleep.sync(true, Some(&path), 74));
        fs::remove_file(&power).unwrap();
        fs::write(path.join("brightness"), "1149").unwrap();
        assert!(!sleep.sync(true, Some(&path), 74));
        sleep.sync(false, Some(&path), 74);
        assert!(sleep.pending());
        fs::write(&power, "0").unwrap();
        sleep.sync(false, Some(&path), 74);
        assert!(!sleep.pending());
    }

    #[test]
    fn disappearing_unreadable_or_powered_off_control_preserves_exact_restore() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = Fixture::new();
        let path = tmp.dir("panel");
        let power = path.join("bl_power");
        fs::write(path.join("max_brightness"), "2047").unwrap();
        fs::write(path.join("brightness"), "1496").unwrap();
        fs::write(&power, "unavailable").unwrap();
        let mut sleep = PanelSleep::default();
        sleep.sync(true, Some(&path), 85);
        assert_eq!(read_level(&path, "brightness"), Some(1496));
        fs::write(&power, "0").unwrap();
        sleep.sync(true, Some(&path), 85);
        assert_eq!(read_level(&path, "bl_power"), Some(4));
        fs::remove_file(&power).unwrap();
        sleep.sync(false, Some(&path), 85);
        assert!(sleep.pending());
        fs::write(&power, "invalid").unwrap();
        sleep.sync(false, Some(&path), 85);
        assert!(sleep.pending());
        fs::write(&power, "4").unwrap();
        fs::set_permissions(&power, fs::Permissions::from_mode(0o444)).unwrap();
        sleep.sync(false, Some(&path), 85);
        assert_eq!(read_level(&path, "brightness"), Some(0));
        assert!(sleep.pending());
        fs::set_permissions(&power, fs::Permissions::from_mode(0o644)).unwrap();
        sleep.sync(false, Some(&path), 85);
        assert_eq!(read_level(&path, "bl_power"), Some(0));
        assert_eq!(read_level(&path, "brightness"), Some(1496));
        assert!(!sleep.pending());
    }

    #[test]
    fn failed_startup_query_retries_with_settings_closed_then_allows_verified_blank() {
        use crate::system_apply::output_query_retry;
        use std::time::Duration;
        let tmp = Fixture::new();
        let connector = tmp.dir("devices/display/drm/card1/card1-eDP-1");
        let backlight = tmp.dir("devices/display/drm/card1/card1-eDP-1/backlight/panel");
        let dt = tmp.dir("firmware");
        fs::write(backlight.join("max_brightness"), "2047").unwrap();
        fs::write(backlight.join("brightness"), "1496").unwrap();
        fs::write(backlight.join("bl_power"), "0").unwrap();
        let mut failures = 0;
        let mut sleep = PanelSleep::default();
        assert_eq!(output_query_retry(&mut failures, false), Some(Duration::from_secs(1)));
        sleep.sync(true, None, 85);
        assert_eq!(read_level(&backlight, "brightness"), Some(1496));
        // A successful retry supplies the real output/connector association.
        assert_eq!(output_query_retry(&mut failures, true), None);
        assert_eq!(failures, 0);
        let bound = bound_backlight(&connector, std::slice::from_ref(&backlight), &dt);
        sleep.sync(true, bound.as_deref(), 85);
        assert_eq!(read_level(&backlight, "brightness"), Some(0));
        for _ in 0..40 { assert!(output_query_retry(&mut failures, false).unwrap() <= Duration::from_secs(30)); }
    }

    #[test]
    fn single_unrelated_backlight_is_never_a_generic_match() {
        let tmp = Fixture::new();
        let connector = tmp.dir("devices/soc/controller/drm/card1/card1-eDP-1");
        let unrelated = tmp.dir("devices/soc/other/backlight/led");
        let directly_bound = tmp.dir("devices/soc/controller/drm/card1/card1-eDP-1/backlight/panel");
        let dt = tmp.dir("firmware");
        for p in [&unrelated, &directly_bound] { fs::write(p.join("max_brightness"), "2047").unwrap(); }
        assert_eq!(bound_backlight(&connector, &[unrelated.clone()], &dt), None);
        assert_eq!(bound_backlight(&connector, &[unrelated, directly_bound.clone()], &dt), Some(directly_bound));
    }

    #[test]
    fn j71b_requires_matching_dt_board_controller_and_backlight() {
        use std::os::unix::fs::symlink;
        let tmp = Fixture::new();
        let dt = tmp.dir("firmware");
        let display = tmp.dir("firmware/soc/display-controller@206200000");
        let led = tmp.dir("firmware/soc/backlight@20e200080");
        let controller = tmp.dir("devices/soc/controller");
        let connector = tmp.dir("devices/soc/controller/drm/card1/card1-eDP-1");
        let bl = tmp.dir("devices/soc/bl/backlight/panel");
        let driver = tmp.dir("devices/soc/bl");
        fs::write(dt.join("model"), "Apple iPad 6 (Wi-Fi)\0").unwrap();
        fs::write(dt.join("compatible"), "apple,j71b\0apple,t8010\0").unwrap();
        fs::write(display.join("compatible"), "apple,t8010-display-pipe\0apple,s8000-display-pipe\0").unwrap();
        fs::write(led.join("compatible"), "apple,t8010-dwi-bl\0apple,dwi-bl\0").unwrap();
        fs::write(bl.join("max_brightness"), "2047").unwrap();
        symlink(&display, controller.join("of_node")).unwrap();
        symlink(&driver, bl.join("device")).unwrap();
        symlink(&led, driver.join("of_node")).unwrap();
        let only = std::slice::from_ref(&bl);
        assert_eq!(bound_backlight(&connector, only, &dt), Some(bl.clone()));
        assert_eq!(bound_backlight(&connector, &[bl.clone(), bl.clone()], &dt), None);
        fs::write(bl.join("max_brightness"), "2048").unwrap();
        assert_eq!(bound_backlight(&connector, only, &dt), None);
        fs::write(bl.join("max_brightness"), "2047").unwrap();
        fs::write(led.join("compatible"), "other").unwrap();
        assert_eq!(bound_backlight(&connector, only, &dt), None);
        fs::write(led.join("compatible"), "apple,t8010-dwi-bl\0apple,dwi-bl\0").unwrap();
        fs::write(display.join("compatible"), "other").unwrap();
        assert_eq!(bound_backlight(&connector, only, &dt), None);
        fs::write(display.join("compatible"), "apple,t8010-display-pipe\0apple,s8000-display-pipe\0").unwrap();
        fs::write(dt.join("compatible"), "apple,j72b\0apple,t8010\0").unwrap();
        assert_eq!(bound_backlight(&connector, only, &dt), None);
    }

    #[test]
    fn calibrated_backlight_range() {
        assert_eq!(level_for_percent(2047, 100), 2047);
        assert!(level_for_percent(2047, 80) < level_for_percent(2047, 90));
        assert_eq!(level_for_percent(1, 10), 1);
        assert!(!internal("Virtual-1"));
    }
}
