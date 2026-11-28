//! Sidebar defaults and durable per-path overrides. Legacy pins remain readable.
use crate::fsmodel::{home_dir, trash_dir};
use std::{env, fs, io};
use std::ffi::OsStr;
use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

pub struct Place {
    pub name: String,
    pub path: PathBuf,
}

fn config_dir() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME").map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".config")).join("aurora-files")
}

fn preferences(dir: &Path) -> io::Result<Vec<(PathBuf, bool)>> {
    let mut prefs = Vec::new();
    match fs::read(dir.join("sidebar")) {
        Ok(data) => {
            for entry in data.split(|c| *c == 0).filter(|e| !e.is_empty()) {
                let path = PathBuf::from(OsStr::from_bytes(&entry[1..]));
                if !matches!(entry[0], b'+' | b'-') || !path.is_absolute() {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid sidebar preference"));
                }
                prefs.push((path, entry[0] == b'+'));
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            match fs::read(dir.join("pinned")) {
                Ok(data) => {
                    for line in data.split(|b| *b == b'\n') {
                        let path = PathBuf::from(OsStr::from_bytes(line));
                        if path.is_absolute() && !prefs.iter().any(|(p, _)| p == &path) {
                            prefs.push((path, true));
                        }
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(e) => return Err(e),
            }
        }
        Err(e) => return Err(e),
    }
    Ok(prefs)
}

fn save_visibility(dir: &Path, path: &Path, visible: bool) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let lock = fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("sidebar.lock"))?;
    while unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) } == -1 {
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted { return Err(e); }
    }
    let mut prefs = preferences(dir)?;
    if let Some((_, value)) = prefs.iter_mut().find(|(p, _)| p == path) {
        *value = visible;
    } else {
        prefs.push((path.to_owned(), visible));
    }
    let tmp = dir.join(format!(".sidebar.{}", std::process::id()));
    let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    let result = (|| {
        for (p, show) in prefs {
            file.write_all(if show { b"+" } else { b"-" })?;
            file.write_all(p.as_os_str().as_bytes())?;
            file.write_all(&[0])?;
        }
        file.sync_all()?;
        fs::rename(&tmp, dir.join("sidebar"))
    })();
    if result.is_err() { let _ = fs::remove_file(tmp); }
    result
}

pub fn set_visible(path: &Path, visible: bool) -> io::Result<()> {
    let path = std::path::absolute(path)?;
    save_visibility(&config_dir(), &path, visible)
}

pub fn open_place(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)?;
    fs::read_dir(path).map(drop)
}

pub fn places() -> Vec<Place> {
    let home = home_dir();
    let mut out: Vec<Place> = ["Home", "Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos"]
        .into_iter().map(|name| Place {
            name: name.into(), path: if name == "Home" { home.clone() } else { home.join(name) },
        }).collect();
    out.push(Place { name: "Root /".into(), path: "/".into() });
    out.push(Place { name: "Trash".into(), path: trash_dir().join("files") });
    for base in ["/mnt", "/media"] {
        if let Ok(entries) = fs::read_dir(base) {
            let mut mounts: Vec<_> = entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
            mounts.sort();
            out.extend(mounts.into_iter().map(|path| Place { name: path.display().to_string(), path }));
        }
    }
    for (path, visible) in preferences(&config_dir()).unwrap_or_default() {
        if !visible { out.retain(|p| p.path != path); }
        else if !out.iter().any(|p| p.path == path) {
            let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
            out.push(Place { name, path });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_legacy_pins_preserves_hidden_and_arbitrary_filenames() {
        let dir = env::temp_dir().join(format!("aurora-sidebar-state-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("pinned"), b"/missing\n/missing\n").unwrap();
        let odd = Path::new(OsStr::from_bytes(b"/folder\n\xff"));
        save_visibility(&dir, Path::new("/missing"), false).unwrap();
        save_visibility(&dir, odd, true).unwrap();
        save_visibility(&dir, Path::new("/missing"), true).unwrap();
        assert_eq!(preferences(&dir).unwrap(), [(PathBuf::from("/missing"), true), (odd.into(),true)]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn activation_creates_parents_and_preserves_conflicting_file() {
        let dir = env::temp_dir().join(format!("aurora-sidebar-create-{}", std::process::id()));
        let folder = dir.join("parent/leaf");
        open_place(&folder).unwrap();
        let file = folder.join("file");
        fs::write(&file, b"keep").unwrap();
        assert!(open_place(&file).is_err());
        assert!(open_place(&file.join("child")).is_err());
        assert_eq!(fs::read(file).unwrap(), b"keep");
        fs::remove_dir_all(dir).unwrap();
    }
}
