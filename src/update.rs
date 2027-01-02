//! Self-update from GitHub Releases: resolves the latest release tag without
//! using the rate-limited GitHub REST API, verifies SHA-256 and ELF architecture,
//! replaces binaries atomically, and signals the WM to reload in place.
use std::env;
use std::ffi::CString;
use std::fs;
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConfigureWindowAux, ConnectionExt as _, StackMode};

use crate::canvas::{Canvas, Color, measure_text};
use crate::model::{Aurora, SettingsTab};
use crate::procutil::{bounded_output, command_exists};
use crate::{AnyResult, INK, MINT_DARK, MUTED};

const DEFAULT_REPO_URL: &str = "https://github.com/ecooxai/aurora-wm";
const UPDATE_CONFIRM_W: u16 = 500;
const UPDATE_PAD: i32 = 22;
const UPDATE_LINE: i32 = 18;
const UPDATE_BUTTON_H: i32 = 34;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReleaseInfo {
    pub(crate) tag: String,
    pub(crate) arch: &'static str,
    pub(crate) newer: bool,
    pub(crate) archive_name: String,
    pub(crate) archive_url: String,
    pub(crate) sha256_url: String,
    pub(crate) target_exe: PathBuf,
    pub(crate) needs_elevation: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum UpdateState {
    #[default]
    Idle,
    Checking,
    Checked(ReleaseInfo),
    Updating(String),
    Error(String),
}

pub(crate) enum UpdateEvent {
    Checked(Result<ReleaseInfo, String>),
    Progress(String),
    ReadyToRestart(String),
    Failed(String),
}

fn repo_url() -> String {
    env::var("AURORA_UPDATE_REPO_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_REPO_URL.to_owned())
}

pub(crate) fn current_arch() -> Option<&'static str> {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    { Some("x86_64") }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    { Some("aarch64") }
    #[cfg(not(any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "aarch64")
    )))]
    { None }
}

fn validate_tag(tag: &str) -> bool {
    let bytes = tag.as_bytes();
    if bytes.len() < 2 || bytes.len() > 64 { return false; }
    if bytes[0] != b'v' || !bytes[1].is_ascii_digit() { return false; }
    if tag.contains("..") { return false; }
    bytes.iter().all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

fn parse_semver(version: &str) -> Option<Vec<u64>> {
    let core = version.trim().strip_prefix(['v', 'V']).unwrap_or(version.trim());
    let numeric = core.split(['-', '+']).next()?;
    let mut parts = Vec::new();
    for segment in numeric.split('.') {
        if segment.is_empty() { return None; }
        parts.push(segment.parse::<u64>().ok()?);
    }
    (!parts.is_empty()).then_some(parts)
}

pub(crate) fn is_newer_version(latest: &str, current: &str) -> bool {
    let (Some(a), Some(b)) = (parse_semver(latest), parse_semver(current)) else {
        return latest.trim().trim_start_matches(['v', 'V']) != current.trim().trim_start_matches(['v', 'V']);
    };
    let len = a.len().max(b.len());
    for i in 0..len {
        let av = *a.get(i).unwrap_or(&0);
        let bv = *b.get(i).unwrap_or(&0);
        if av != bv {
            return av > bv;
        }
    }
    false
}

fn extract_tag_from_url(url: &str) -> Option<String> {
    let (_, after) = url.rsplit_once("/releases/tag/")?;
    let tag = after.split(['?', '#', '/']).next()?.trim();
    validate_tag(tag).then(|| tag.to_owned())
}

fn target_executable() -> PathBuf {
    env::current_exe()
        .ok()
        .map(|p| {
            let text = p.to_string_lossy();
            PathBuf::from(text.strip_suffix(" (deleted)").unwrap_or(&text))
        })
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from("/usr/local/bin/aurora-wm"))
}

fn dir_writable(dir: &Path) -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = dir;
        false
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let Ok(cpath) = CString::new(dir.as_os_str().as_bytes()) else { return false; };
        unsafe { libc::access(cpath.as_ptr(), libc::W_OK) == 0 }
    }
}

fn running_as_root() -> bool {
    #[cfg(target_arch = "wasm32")]
    { false }
    #[cfg(not(target_arch = "wasm32"))]
    { unsafe { libc::geteuid() == 0 } }
}

fn resolve_latest_tag(repo: &str) -> Result<String, String> {
    let url = format!("{repo}/releases/latest");
    if command_exists("curl") {
        let mut cmd = Command::new("curl");
        cmd.args([
            "-fsSLI",
            "--connect-timeout", "10",
            "--max-time", "20",
            "-o", "/dev/null",
            "-w", "%{url_effective}",
            &url,
        ]);
        let out = bounded_output(&mut cmd, "curl", Duration::from_secs(25))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            let msg = err.lines().last().unwrap_or("request failed").trim();
            return Err(format!("Check failed: {msg}"));
        }
        let final_url = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        return extract_tag_from_url(&final_url)
            .ok_or_else(|| format!("Could not read release tag from {final_url}"));
    }
    if command_exists("wget") {
        let mut cmd = Command::new("wget");
        cmd.args(["--spider", "--max-redirect=10", "-T", "20", &url]);
        let out = bounded_output(&mut cmd, "wget", Duration::from_secs(25))?;
        if !out.status.success() {
            return Err("Check failed: wget could not reach GitHub".into());
        }
        let stderr = String::from_utf8_lossy(&out.stderr);
        for line in stderr.lines().rev() {
            if let Some(tag) = extract_tag_from_url(line) {
                return Ok(tag);
            }
        }
        return Err("Could not read latest release tag".into());
    }
    Err("Install curl or wget to check for updates".into())
}

fn download_file(url: &str, dest: &Path, timeout_secs: u64) -> Result<(), String> {
    if command_exists("curl") {
        let mut cmd = Command::new("curl");
        cmd.args([
            "-fsSL",
            "--connect-timeout", "15",
            "--max-time", &timeout_secs.to_string(),
            "-o",
        ])
        .arg(dest)
        .arg(url);
        let out = bounded_output(&mut cmd, "curl", Duration::from_secs(timeout_secs + 10))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            let msg = err.lines().last().unwrap_or("download failed").trim();
            return Err(format!("Download failed: {msg}"));
        }
        return Ok(());
    }
    if command_exists("wget") {
        let mut cmd = Command::new("wget");
        cmd.args(["-q", "-T", "30", "-O"]).arg(dest).arg(url);
        let out = bounded_output(&mut cmd, "wget", Duration::from_secs(timeout_secs + 10))?;
        if !out.status.success() {
            return Err("Download failed via wget".into());
        }
        return Ok(());
    }
    Err("Install curl or wget to download updates".into())
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn parse_sha256_file(contents: &str, expected_filename: &str, allow_basename: bool) -> Result<String, String> {
    let mut basename_match: Option<String> = None;
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') { continue; }
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let Some(hash) = parts.next() else { continue; };
        let Some(rest) = parts.next() else { continue; };
        let name = rest.trim_start().trim_start_matches('*');
        if !is_sha256_hex(hash) { continue; }
        if name == expected_filename {
            return Ok(hash.to_ascii_lowercase());
        }
        if allow_basename && basename_match.is_none()
            && Path::new(name).file_name().and_then(|n| n.to_str()) == Some(expected_filename)
        {
            basename_match = Some(hash.to_ascii_lowercase());
        }
    }
    basename_match.ok_or_else(|| format!("No SHA-256 entry for {expected_filename}"))
}

fn file_sha256(path: &Path) -> Result<String, String> {
    let mut cmd = Command::new("sha256sum");
    cmd.arg(path);
    let out = bounded_output(&mut cmd, "sha256sum", Duration::from_secs(60))?;
    if !out.status.success() {
        return Err(format!("sha256sum failed on {}", path.display()));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let hash = text.split_whitespace().next().unwrap_or("");
    if !is_sha256_hex(hash) {
        return Err("Unexpected sha256sum output".into());
    }
    Ok(hash.to_ascii_lowercase())
}

fn verify_tar_entries(listing: &str) -> Result<String, String> {
    let mut top: Option<String> = None;
    let mut count = 0usize;
    for raw in listing.lines() {
        let entry = raw.trim();
        if entry.is_empty() { continue; }
        count += 1;
        let path = Path::new(entry);
        if path.is_absolute() {
            return Err(format!("Refusing absolute archive entry: {entry}"));
        }
        let mut first_normal: Option<String> = None;
        for comp in path.components() {
            match comp {
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    return Err(format!("Refusing unsafe archive entry: {entry}"));
                }
                Component::CurDir => {}
                Component::Normal(seg) => {
                    if first_normal.is_none() {
                        first_normal = Some(seg.to_string_lossy().into_owned());
                    }
                }
            }
        }
        let Some(root_seg) = first_normal else { continue; };
        match &top {
            None => top = Some(root_seg),
            Some(existing) if existing != &root_seg => {
                return Err("Archive has unexpected top-level layout".into());
            }
            Some(_) => {}
        }
    }
    if count == 0 {
        return Err("Downloaded archive is empty".into());
    }
    top.ok_or_else(|| "Archive missing release directory".into())
}

fn expected_elf_machine(arch: &str) -> Option<u16> {
    match arch {
        "x86_64" => Some(62),
        "aarch64" => Some(183),
        _ => None,
    }
}

fn verify_elf_for_arch(path: &Path, arch: &str) -> Result<(), String> {
    let Some(expected) = expected_elf_machine(arch) else {
        return Err(format!("Unsupported architecture: {arch}"));
    };
    let mut file = fs::File::open(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    let mut header = [0u8; 20];
    file.read_exact(&mut header).map_err(|_| format!("{} is too small to be an ELF binary", path.display()))?;
    if &header[0..4] != b"\x7fELF" || header[4] != 2 || header[5] != 1 {
        return Err(format!("{} is not a 64-bit little-endian ELF executable", path.display()));
    }
    let machine = u16::from_le_bytes([header[18], header[19]]);
    if machine != expected {
        return Err(format!("Binary architecture mismatch (ELF machine {machine}, expected {expected})"));
    }
    Ok(())
}

fn verify_stage_manifest(stage: &Path) -> Result<(), String> {
    let manifest = stage.join("FILES.sha256");
    let Ok(contents) = fs::read_to_string(&manifest) else {
        return Ok(());
    };
    for rel in ["aurora-wm", "aurora-files", "aurora-renice", "install.sh"] {
        let candidate = stage.join(rel);
        if !candidate.is_file() { continue; }
        let expected = parse_sha256_file(&contents, rel, false)?;
        let actual = file_sha256(&candidate)?;
        if actual != expected {
            return Err(format!("Checksum mismatch for {rel} inside archive"));
        }
    }
    Ok(())
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Result<Self, String> {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let base = env::temp_dir();
        for _ in 0..32 {
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let path = base.join(format!("{prefix}-{}-{n}", std::process::id()));
            if fs::create_dir(&path).is_ok() {
                let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o700));
                return Ok(Self(path));
            }
        }
        Err("Could not create temporary update directory".into())
    }

    fn path(&self) -> &Path { &self.0 }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn atomic_replace_file(source: &Path, dest: &Path, mode: u32) -> Result<(), String> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let parent = dest.parent().ok_or_else(|| format!("Invalid destination path: {}", dest.display()))?;
    let name = dest.file_name().and_then(|n| n.to_str()).unwrap_or("aurora");
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".{name}.new.{}.{seq}", std::process::id()));
    let result = (|| -> Result<(), String> {
        fs::copy(source, &tmp).map_err(|e| format!("Failed writing {}: {e}", tmp.display()))?;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(mode))
            .map_err(|e| format!("Failed setting permissions on {}: {e}", tmp.display()))?;
        fs::rename(&tmp, dest).map_err(|e| format!("Failed replacing {}: {e}", dest.display()))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn prefix_for_exe(exe: &Path) -> PathBuf {
    if let Some(bin_dir) = exe.parent() {
        if bin_dir.file_name().and_then(|n| n.to_str()) == Some("bin") {
            if let Some(prefix) = bin_dir.parent() {
                if !prefix.as_os_str().is_empty() {
                    return prefix.to_path_buf();
                }
            }
        }
    }
    PathBuf::from("/usr/local")
}

fn install_user_writable(stage: &Path, target_exe: &Path) -> Result<(), String> {
    let target_dir = target_exe.parent().ok_or("Invalid target executable path")?;
    let is_bin_dir = target_dir.file_name().and_then(|n| n.to_str()) == Some("bin");

    atomic_replace_file(&stage.join("aurora-wm"), target_exe, 0o755)?;

    let staged_files = stage.join("aurora-files");
    let dest_files = target_dir.join("aurora-files");
    if staged_files.is_file() && (dest_files.exists() || is_bin_dir) {
        atomic_replace_file(&staged_files, &dest_files, 0o755)?;
    }

    let staged_renice = stage.join("aurora-renice");
    if staged_renice.is_file() {
        let sibling_renice = target_dir.join("aurora-renice");
        let libexec_renice = target_dir.parent().map(|p| p.join("libexec/aurora-renice"));
        if sibling_renice.exists() {
            atomic_replace_file(&staged_renice, &sibling_renice, 0o755)?;
        } else if let Some(dest) = libexec_renice.filter(|p| p.exists() && p.parent().is_some_and(dir_writable)) {
            atomic_replace_file(&staged_renice, &dest, 0o755)?;
        }
    }

    let staged_startx = stage.join("scripts/startxaurora");
    let dest_startx = target_dir.join("startxaurora");
    if staged_startx.is_file() && dest_startx.exists() {
        let staged_xinit = stage.join("scripts/aurora-xinitrc");
        let prefix = prefix_for_exe(target_exe);
        let dest_xinit = prefix.join("libexec/aurora-xinitrc");
        if staged_xinit.is_file() && dest_xinit.parent().is_some_and(dir_writable) {
            let _ = atomic_replace_file(&staged_xinit, &dest_xinit, 0o755);
            if let Ok(text) = fs::read_to_string(&staged_startx) {
                let rewritten = text.replace("/usr/local/libexec/aurora-xinitrc", &dest_xinit.to_string_lossy());
                let tmp = stage.join("startxaurora.rewritten");
                if fs::write(&tmp, rewritten).is_ok() {
                    let _ = atomic_replace_file(&tmp, &dest_startx, 0o755);
                }
            }
        }
    }
    Ok(())
}

fn install_privileged(stage: &Path, target_exe: &Path) -> Result<(), String> {
    let install_sh = stage.join("install.sh");
    if !install_sh.is_file() {
        return Err("Release archive does not contain install.sh".into());
    }
    let prefix = prefix_for_exe(target_exe);
    let prefix_arg = format!("PREFIX={}", prefix.display());
    let bin_arg = format!("BIN_PATH={}", target_exe.display());

    let mut cmd = if running_as_root() {
        let mut c = Command::new("/bin/sh");
        c.arg(&install_sh)
            .env("NO_RESTART", "1")
            .env("PREFIX", &prefix)
            .env("BIN_PATH", target_exe);
        c
    } else if command_exists("sudo")
        && Command::new("sudo")
            .args(["-n", "true"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    {
        let mut c = Command::new("sudo");
        c.args(["-n", "env", "NO_RESTART=1", &prefix_arg, &bin_arg, "/bin/sh"])
            .arg(&install_sh);
        c
    } else if command_exists("pkexec") {
        let mut c = Command::new("pkexec");
        c.args(["env", "NO_RESTART=1", &prefix_arg, &bin_arg, "/bin/sh"])
            .arg(&install_sh);
        c
    } else {
        let dir = target_exe.parent().unwrap_or_else(|| Path::new("/usr/local/bin"));
        return Err(format!("Root required to update {} (no sudo -n or pkexec)", dir.display()));
    };

    let out = bounded_output(&mut cmd, "install.sh", Duration::from_secs(120))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let msg = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("installer failed").trim();
        return Err(format!("Install failed: {msg}"));
    }
    Ok(())
}

pub(crate) fn check_latest_release() -> Result<ReleaseInfo, String> {
    let Some(arch) = current_arch() else {
        return Err("Self-update is only supported on native Linux builds".into());
    };
    let repo = repo_url();
    let tag = resolve_latest_tag(&repo)?;
    let archive_name = format!("aurora-wm-{tag}-linux-{arch}.tar.gz");
    let archive_url = format!("{repo}/releases/download/{tag}/{archive_name}");
    let sha256_url = format!("{archive_url}.sha256");
    let target_exe = target_executable();
    let needs_elevation = !running_as_root() && !target_exe.parent().is_some_and(dir_writable);
    let newer = is_newer_version(&tag, env!("CARGO_PKG_VERSION"));
    Ok(ReleaseInfo {
        tag,
        arch,
        newer,
        archive_name,
        archive_url,
        sha256_url,
        target_exe,
        needs_elevation,
    })
}

pub(crate) fn perform_update(release: &ReleaseInfo, tx: &mpsc::Sender<UpdateEvent>) -> Result<String, String> {
    let work = TempDir::new("aurora-update")?;
    let archive_path = work.path().join(&release.archive_name);
    let sha_path = work.path().join(format!("{}.sha256", release.archive_name));

    let _ = tx.send(UpdateEvent::Progress(format!("Downloading {}…", release.tag)));
    download_file(&release.sha256_url, &sha_path, 30)?;
    download_file(&release.archive_url, &archive_path, 300)?;

    let _ = tx.send(UpdateEvent::Progress("Verifying SHA-256…".into()));
    let sha_contents = fs::read_to_string(&sha_path).map_err(|e| format!("Cannot read .sha256: {e}"))?;
    let expected_hash = parse_sha256_file(&sha_contents, &release.archive_name, true)?;
    let actual_hash = file_sha256(&archive_path)?;
    if actual_hash != expected_hash {
        return Err("Archive SHA-256 verification failed".into());
    }

    let _ = tx.send(UpdateEvent::Progress("Extracting archive…".into()));
    let mut list_cmd = Command::new("tar");
    list_cmd.arg("-tzf").arg(&archive_path);
    let list_out = bounded_output(&mut list_cmd, "tar", Duration::from_secs(30))?;
    if !list_out.status.success() {
        return Err("Failed to inspect downloaded archive".into());
    }
    let stage_name = verify_tar_entries(&String::from_utf8_lossy(&list_out.stdout))?;

    let extract_dir = work.path().join("extract");
    fs::create_dir(&extract_dir).map_err(|e| format!("Cannot create extract dir: {e}"))?;
    let mut extract_cmd = Command::new("tar");
    extract_cmd.args(["--no-same-owner", "-xzf"]).arg(&archive_path).arg("-C").arg(&extract_dir);
    let extract_out = bounded_output(&mut extract_cmd, "tar", Duration::from_secs(60))?;
    if !extract_out.status.success() {
        return Err("Failed to extract release archive".into());
    }

    let stage = extract_dir.join(&stage_name);
    let staged_wm = stage.join("aurora-wm");
    if !staged_wm.is_file() {
        return Err("Release archive is missing aurora-wm".into());
    }
    verify_stage_manifest(&stage)?;
    verify_elf_for_arch(&staged_wm, release.arch)?;
    let staged_files = stage.join("aurora-files");
    if staged_files.is_file() {
        verify_elf_for_arch(&staged_files, release.arch)?;
    }
    let expected_wm_hash = file_sha256(&staged_wm)?;

    let _ = tx.send(UpdateEvent::Progress("Replacing binaries…".into()));
    if !release.needs_elevation {
        install_user_writable(&stage, &release.target_exe)?;
    } else {
        install_privileged(&stage, &release.target_exe)?;
    }

    let installed_hash = file_sha256(&release.target_exe)?;
    if installed_hash != expected_wm_hash {
        return Err("Installed binary checksum does not match verified release".into());
    }

    let _ = tx.send(UpdateEvent::Progress(format!("Reloading {}…", release.tag)));
    Ok(release.tag.clone())
}

// --------------------------------------------------------- UI & confirmation

fn wrap_px(font: &rusttype::Font<'static>, text: &str, size: f32, max: i32) -> Vec<String> {
    let max = max.max(40);
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split(' ') {
        let candidate = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
        if measure_text(font, &candidate, size) <= max {
            line = candidate;
            continue;
        }
        if !line.is_empty() {
            lines.push(std::mem::take(&mut line));
        }
        if measure_text(font, word, size) <= max {
            line = word.to_string();
        } else {
            // Break long unspaced tokens (e.g. long filesystem paths) so they never overflow.
            for ch in word.chars() {
                line.push(ch);
                if measure_text(font, &line, size) > max && line.len() > ch.len_utf8() {
                    line.pop();
                    lines.push(std::mem::take(&mut line));
                    line.push(ch);
                }
            }
        }
    }
    if !line.is_empty() { lines.push(line); }
    lines
}

struct UpdateConfirmLayout {
    title: String,
    button: &'static str,
    detail: Vec<String>,
    summary: Vec<String>,
    steps: Vec<String>,
    box_y: i32,
    box_h: i32,
    buttons_y: i32,
    height: i32,
}

impl Aurora {
    pub(crate) fn about_update_button_rect(&self) -> (i32, i32, i32, i32) {
        let sx = crate::SIDEBAR_WIDTH + 24;
        let label = self.about_update_button_label();
        let w = (measure_text(&self.bold, label, 13.0) + 28).max(94);
        (sx, 58, w, 34)
    }

    pub(crate) fn about_update_button_label(&self) -> &'static str {
        match &self.update_state {
            UpdateState::Idle => "Update",
            UpdateState::Checking => "Checking…",
            UpdateState::Checked(info) => if info.newer { "Update" } else { "Reinstall" },
            UpdateState::Updating(_) => "Updating…",
            UpdateState::Error(_) => "Update",
        }
    }

    pub(crate) fn about_update_status(&self) -> (String, Color) {
        match &self.update_state {
            UpdateState::Idle => ("Replace current WM with latest GitHub release".into(), MUTED),
            UpdateState::Checking => ("Checking latest GitHub release…".into(), MINT_DARK),
            UpdateState::Checked(info) if info.newer => (format!("{} available · click Update", info.tag), MINT_DARK),
            UpdateState::Checked(info) => (format!("Up to date ({})", info.tag), MINT_DARK),
            UpdateState::Updating(step) => (step.clone(), MINT_DARK),
            UpdateState::Error(err) => (err.clone(), Color::rgb(196, 62, 74)),
        }
    }

    pub(crate) fn trigger_about_update_button(&mut self) -> AnyResult<()> {
        match self.update_state.clone() {
            UpdateState::Checking | UpdateState::Updating(_) => Ok(()),
            UpdateState::Checked(info) => self.show_update_confirm(info),
            UpdateState::Idle | UpdateState::Error(_) => self.start_update_check(),
        }
    }

    pub(crate) fn start_update_check(&mut self) -> AnyResult<()> {
        if self.update_rx.is_some() { return Ok(()); }
        self.update_state = UpdateState::Checking;
        let (tx, rx) = mpsc::channel();
        self.update_rx = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(UpdateEvent::Checked(check_latest_release()));
        });
        if self.settings_visible && self.settings.tab == SettingsTab::About {
            self.redraw_settings()?;
        }
        Ok(())
    }

    pub(crate) fn start_wm_update(&mut self, release: ReleaseInfo) -> AnyResult<()> {
        if self.update_rx.is_some() { return Ok(()); }
        self.update_state = UpdateState::Updating(format!("Downloading {}…", release.tag));
        let (tx, rx) = mpsc::channel();
        self.update_rx = Some(rx);
        thread::spawn(move || {
            match perform_update(&release, &tx) {
                Ok(tag) => { let _ = tx.send(UpdateEvent::ReadyToRestart(tag)); }
                Err(err) => { let _ = tx.send(UpdateEvent::Failed(err)); }
            }
        });
        if self.settings_visible && self.settings.tab == SettingsTab::About {
            self.redraw_settings()?;
        }
        Ok(())
    }

    pub(crate) fn poll_wm_update(&mut self) -> AnyResult<bool> {
        let mut changed = false;
        let mut open_confirm: Option<ReleaseInfo> = None;
        let mut restart_tag: Option<String> = None;
        let mut disconnected = false;
        let mut finished = false;
        if let Some(rx) = self.update_rx.as_ref() {
            loop {
                match rx.try_recv() {
                    Ok(UpdateEvent::Checked(Ok(info))) => {
                        finished = true;
                        changed = true;
                        if info.newer {
                            open_confirm = Some(info.clone());
                        }
                        self.update_state = UpdateState::Checked(info);
                    }
                    Ok(UpdateEvent::Checked(Err(err))) => {
                        finished = true;
                        changed = true;
                        eprintln!("aurora-wm: update check failed: {err}");
                        self.update_state = UpdateState::Error(err);
                    }
                    Ok(UpdateEvent::Progress(step)) => {
                        changed = true;
                        self.update_state = UpdateState::Updating(step);
                    }
                    Ok(UpdateEvent::ReadyToRestart(tag)) => {
                        finished = true;
                        changed = true;
                        restart_tag = Some(tag);
                    }
                    Ok(UpdateEvent::Failed(err)) => {
                        finished = true;
                        changed = true;
                        eprintln!("aurora-wm: update failed: {err}");
                        self.update_state = UpdateState::Error(err.clone());
                        if !self.settings_visible {
                            self.topbar_notice = Some((format!("Update failed: {err}"), Instant::now() + Duration::from_secs(6)));
                            self.redraw_topbar()?;
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        if finished || disconnected {
            self.update_rx = None;
            if disconnected && !finished {
                self.update_state = UpdateState::Error("Update stopped unexpectedly".into());
                changed = true;
            }
        }
        if changed && self.settings_visible && self.settings.tab == SettingsTab::About {
            self.redraw_settings()?;
        }
        if let Some(info) = open_confirm {
            self.show_update_confirm(info)?;
        }
        if let Some(tag) = restart_tag {
            eprintln!("aurora-wm: updated to {tag}; reloading in place");
            self.restart_in_place();
            // Only reached if exec() failed.
            self.update_state = UpdateState::Error("Installed update, but reload failed".into());
            if self.settings_visible && self.settings.tab == SettingsTab::About {
                self.redraw_settings()?;
            }
        }
        Ok(changed)
    }

    fn update_confirm_layout(&self, info: &ReleaseInfo) -> UpdateConfirmLayout {
        let w = UPDATE_CONFIRM_W.min(self.screen_width.saturating_sub(16));
        let text_w = i32::from(w) - 2 * UPDATE_PAD;
        let title = if info.newer {
            format!("Update Aurora WM to {}?", info.tag)
        } else {
            format!("Replace Aurora WM with {}?", info.tag)
        };
        let button = if info.newer { "Update" } else { "Replace" };
        let detail_text = format!(
            "Current version: v{}. Downloads the verified GitHub release, replaces Aurora binaries atomically, and reloads Aurora WM in place. Open windows stay running.",
            env!("CARGO_PKG_VERSION")
        );
        let detail = wrap_px(&self.regular, &detail_text, 13.0, text_w);
        let mut summary = wrap_px(&self.bold, &info.archive_name, 12.5, text_w - 24);
        let target_label = if info.needs_elevation {
            format!("Target: {} (via sudo/pkexec)", info.target_exe.display())
        } else {
            format!("Target: {}", info.target_exe.display())
        };
        summary.extend(wrap_px(&self.regular, &target_label, 11.5, text_w - 24));
        let steps = [
            "Download release archive and .sha256 from GitHub",
            "Verify SHA-256 checksum and binary architecture",
            "Atomically replace installed Aurora binaries",
            "Reload Aurora WM in place (same PID)",
        ]
        .iter()
        .flat_map(|s| wrap_px(&self.regular, &format!("• {s}"), 11.0, text_w - 24))
        .collect::<Vec<_>>();
        let box_y = 50 + detail.len() as i32 * UPDATE_LINE + 26;
        let box_h = 12 + summary.len() as i32 * UPDATE_LINE + 10 + steps.len() as i32 * 16 + 10;
        let buttons_y = box_y + box_h + 18;
        UpdateConfirmLayout {
            title,
            button,
            detail,
            summary,
            steps,
            box_y,
            box_h,
            buttons_y,
            height: buttons_y + UPDATE_BUTTON_H + 18,
        }
    }

    pub(crate) fn update_confirm_geometry(&self, info: &ReleaseInfo) -> (i16, i16, u16, u16) {
        let h = self.update_confirm_layout(info).height as u16;
        let w = UPDATE_CONFIRM_W.min(self.screen_width.saturating_sub(16));
        let x = ((self.screen_width.saturating_sub(w)) / 2) as i16;
        let y = ((self.screen_height.saturating_sub(h)) / 3) as i16;
        (x, y, w, h)
    }

    pub(crate) fn show_update_confirm(&mut self, info: ReleaseInfo) -> AnyResult<()> {
        self.hide_close_confirm()?;
        self.confirm_update = Some(info);
        let (x, y, w, h) = self.confirm_geometry();
        self.conn.configure_window(
            self.ui.confirm_dialog,
            &ConfigureWindowAux::new()
                .x(i32::from(x))
                .y(i32::from(y))
                .width(u32::from(w))
                .height(u32::from(h))
                .stack_mode(StackMode::ABOVE),
        )?;
        self.conn.map_window(self.ui.confirm_dialog)?;
        self.redraw_update_confirm()
    }

    fn update_confirm_buttons(&self, w: i32, button: &str) -> ((i32, i32), (i32, i32)) {
        let go_w = (measure_text(&self.bold, button, 13.0) + 36).max(96);
        let go_x = w - UPDATE_PAD - go_w;
        ((go_x - 12 - 96, 96), (go_x, go_w))
    }

    pub(crate) fn redraw_update_confirm(&self) -> AnyResult<()> {
        let Some(info) = self.confirm_update.as_ref() else { return Ok(()); };
        let layout = self.update_confirm_layout(info);
        let (_, _, w, h) = self.confirm_geometry();
        let wi = i32::from(w);
        let mut c = Canvas::new(w, h, Color::rgb(247, 252, 255));
        c.draw_round_rect(0, 0, wi, i32::from(h), 14, Color::rgb(250, 254, 255));
        c.draw_round_rect(0, 0, wi, i32::from(h), 14, Color::rgba(176, 198, 210, 70));
        c.draw_text(&self.bold, &layout.title, UPDATE_PAD, 18, 17.0, INK);
        for (i, line) in layout.detail.iter().enumerate() {
            c.draw_text(&self.regular, line, UPDATE_PAD, 50 + i as i32 * UPDATE_LINE, 13.0, MUTED);
        }
        c.draw_text(&self.bold, "Release", UPDATE_PAD, layout.box_y - 18, 11.0, MINT_DARK);
        c.draw_round_rect(
            UPDATE_PAD - 4,
            layout.box_y,
            wi - 2 * UPDATE_PAD + 8,
            layout.box_h,
            8,
            Color::rgb(33, 42, 52),
        );
        let mut ty = layout.box_y + 8;
        for (i, line) in layout.summary.iter().enumerate() {
            let color = if i == 0 { Color::rgb(176, 240, 214) } else { Color::rgb(180, 200, 214) };
            let font = if i == 0 { &self.bold } else { &self.regular };
            c.draw_text(font, line, UPDATE_PAD + 8, ty, if i == 0 { 12.5 } else { 11.5 }, color);
            ty += UPDATE_LINE;
        }
        ty += 6;
        for line in &layout.steps {
            c.draw_text(&self.regular, line, UPDATE_PAD + 8, ty, 11.0, Color::rgb(222, 232, 240));
            ty += 16;
        }
        let (cancel, go) = self.update_confirm_buttons(wi, layout.button);
        c.draw_round_rect(cancel.0, layout.buttons_y, cancel.1, UPDATE_BUTTON_H, 10, Color::rgba(224, 236, 242, 220));
        c.draw_text_center(&self.bold, "Cancel", cancel.0 + cancel.1 / 2, layout.buttons_y + 8, 13.0, INK);
        c.draw_round_rect(go.0, layout.buttons_y, go.1, UPDATE_BUTTON_H, 10, Color::rgba(29, 145, 137, 235));
        c.draw_text_center(&self.bold, layout.button, go.0 + go.1 / 2, layout.buttons_y + 8, 13.0, Color::rgb(255, 255, 255));
        self.upload_canvas(self.ui.confirm_dialog, &c)
    }

    pub(crate) fn handle_update_confirm_click(&mut self, x: i32, y: i32) -> AnyResult<()> {
        let Some(info) = self.confirm_update.clone() else { return Ok(()); };
        let layout = self.update_confirm_layout(&info);
        let (_, _, w, _) = self.confirm_geometry();
        let (cancel, go) = self.update_confirm_buttons(i32::from(w), layout.button);
        if !(layout.buttons_y..=layout.buttons_y + UPDATE_BUTTON_H).contains(&y) {
            return Ok(());
        }
        if (go.0..=go.0 + go.1).contains(&x) {
            self.hide_close_confirm()?;
            self.start_wm_update(info)?;
        } else if (cancel.0..=cancel.0 + cancel.1).contains(&x) {
            self.hide_close_confirm()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tag_extraction_and_validation_reject_unsafe_values() {
        assert_eq!(
            extract_tag_from_url("https://github.com/ecooxai/aurora-wm/releases/tag/v0.6.9"),
            Some("v0.6.9".into())
        );
        assert_eq!(
            extract_tag_from_url("https://github.com/ecooxai/aurora-wm/releases/tag/v0.6.10?foo=1"),
            Some("v0.6.10".into())
        );
        assert_eq!(extract_tag_from_url("https://github.com/ecooxai/aurora-wm/releases/tag/../etc"), None);
        assert_eq!(extract_tag_from_url("https://github.com/ecooxai/aurora-wm/releases/tag/v0.6.9;rm"), None);
        assert_eq!(extract_tag_from_url("https://github.com/ecooxai/aurora-wm/releases"), None);
    }

    #[test]
    fn semver_comparison_handles_multi_digit_and_short_versions() {
        assert!(is_newer_version("v0.6.10", "0.6.9"));
        assert!(is_newer_version("v0.7.0", "0.6.9"));
        assert!(is_newer_version("v1.0", "0.6.9"));
        assert!(!is_newer_version("v0.6.9", "0.6.9"));
        assert!(!is_newer_version("v0.6.8", "0.6.9"));
    }

    #[test]
    fn sha256_parsing_matches_exact_filename() {
        let hash = "6aa1fb201025fdece51f5df262b7ff7c9be45f9cd6ef8814a5a60a7e239006f1";
        let text = format!("{hash}  aurora-wm-v0.6.9-linux-x86_64.tar.gz\n");
        assert_eq!(parse_sha256_file(&text, "aurora-wm-v0.6.9-linux-x86_64.tar.gz", true).unwrap(), hash);
        assert!(parse_sha256_file(&text, "other.tar.gz", true).is_err());
        assert!(parse_sha256_file("notahash  aurora-wm-v0.6.9-linux-x86_64.tar.gz\n", "aurora-wm-v0.6.9-linux-x86_64.tar.gz", true).is_err());
        let nested = format!("0000000000000000000000000000000000000000000000000000000000000000  sub/aurora-wm\n{hash}  aurora-wm\n");
        assert_eq!(parse_sha256_file(&nested, "aurora-wm", false).unwrap(), hash);
    }

    #[test]
    fn tar_entry_validation_rejects_traversal_and_multiple_roots() {
        assert_eq!(
            verify_tar_entries("v0.6.9-linux-x86_64/\nv0.6.9-linux-x86_64/aurora-wm\nv0.6.9-linux-x86_64/install.sh\n").unwrap(),
            "v0.6.9-linux-x86_64"
        );
        assert!(verify_tar_entries("/etc/passwd\n").is_err());
        assert!(verify_tar_entries("v0.6.9-linux-x86_64/../evil\n").is_err());
        assert!(verify_tar_entries("dir-a/aurora-wm\ndir-b/other\n").is_err());
        assert!(verify_tar_entries("").is_err());
    }

    #[test]
    fn elf_check_and_atomic_replacement_work_on_writable_target() {
        let work = TempDir::new("aurora-update-test").unwrap();
        let src = work.path().join("aurora-wm-new");
        let dst = work.path().join("aurora-wm");
        let mut fake_elf = vec![0u8; 64];
        fake_elf[0..4].copy_from_slice(b"\x7fELF");
        fake_elf[4] = 2; // 64-bit
        fake_elf[5] = 1; // little-endian
        let arch = current_arch().unwrap_or("x86_64");
        let machine = expected_elf_machine(arch).unwrap();
        fake_elf[18..20].copy_from_slice(&machine.to_le_bytes());
        fs::write(&src, &fake_elf).unwrap();
        fs::write(&dst, b"old-binary").unwrap();

        verify_elf_for_arch(&src, arch).unwrap();
        let wrong_arch = if arch == "x86_64" { "aarch64" } else { "x86_64" };
        assert!(verify_elf_for_arch(&src, wrong_arch).is_err());

        atomic_replace_file(&src, &dst, 0o755).unwrap();
        assert_eq!(fs::read(&dst).unwrap(), fake_elf);
        assert_eq!(fs::metadata(&dst).unwrap().permissions().mode() & 0o777, 0o755);
    }

    #[test]
    fn end_to_end_update_downloads_verifies_and_replaces_atomically() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;

        let Some(arch) = current_arch() else { return; };
        let work = TempDir::new("aurora-e2e-update").unwrap();
        let tag = "v9.9.9";
        let stage_name = format!("{tag}-linux-{arch}");
        let stage_dir = work.path().join(&stage_name);
        fs::create_dir(&stage_dir).unwrap();

        // Build valid-architecture ELF payloads for aurora-wm and aurora-files.
        let mut wm_elf = vec![0u8; 128];
        wm_elf[0..4].copy_from_slice(b"\x7fELF");
        wm_elf[4] = 2;
        wm_elf[5] = 1;
        wm_elf[18..20].copy_from_slice(&expected_elf_machine(arch).unwrap().to_le_bytes());
        wm_elf[64..72].copy_from_slice(b"NEW-WM!!");
        fs::write(stage_dir.join("aurora-wm"), &wm_elf).unwrap();

        let mut files_elf = wm_elf.clone();
        files_elf[64..75].copy_from_slice(b"NEW-FILES!!");
        fs::write(stage_dir.join("aurora-files"), &files_elf).unwrap();

        let wm_hash = file_sha256(&stage_dir.join("aurora-wm")).unwrap();
        let files_hash = file_sha256(&stage_dir.join("aurora-files")).unwrap();
        fs::write(
            stage_dir.join("FILES.sha256"),
            format!("{wm_hash}  aurora-wm\n{files_hash}  aurora-files\n"),
        )
        .unwrap();

        let archive_name = format!("aurora-wm-{tag}-linux-{arch}.tar.gz");
        let archive_path = work.path().join(&archive_name);
        let tar_status = Command::new("tar")
            .args(["-czf"])
            .arg(&archive_path)
            .arg("-C")
            .arg(work.path())
            .arg(&stage_name)
            .status()
            .unwrap();
        assert!(tar_status.success());

        let archive_bytes = fs::read(&archive_path).unwrap();
        let archive_hash = file_sha256(&archive_path).unwrap();
        let sha_bytes = format!("{archive_hash}  {archive_name}\n").into_bytes();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let base = format!("http://127.0.0.1:{port}");
        let archive_route = format!("/releases/download/{tag}/{archive_name}");
        let sha_route = format!("{archive_route}.sha256");
        let bad_sha_route = format!("{archive_route}.bad.sha256");

        let server = {
            let archive_name = archive_name.clone();
            let archive_bytes = archive_bytes.clone();
            let sha_bytes = sha_bytes.clone();
            let archive_route = archive_route.clone();
            let sha_route = sha_route.clone();
            let bad_sha_route = bad_sha_route.clone();
            thread::spawn(move || {
                for stream in listener.incoming().take(6).flatten() {
                    let mut reader = BufReader::new(&stream);
                    let mut request_line = String::new();
                    if reader.read_line(&mut request_line).is_err() { continue; }
                    let mut parts = request_line.split_whitespace();
                    let method = parts.next().unwrap_or("GET");
                    let path = parts.next().unwrap_or("/");
                    let mut writer = stream;
                    if path == "/releases/latest" {
                        let resp = format!(
                            "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{port}/releases/tag/{tag}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        );
                        let _ = writer.write_all(resp.as_bytes());
                    } else if path == format!("/releases/tag/{tag}") {
                        let resp = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n";
                        let _ = writer.write_all(resp.as_bytes());
                        if method != "HEAD" { let _ = writer.write_all(b"ok"); }
                    } else if path == sha_route {
                        let resp = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", sha_bytes.len());
                        let _ = writer.write_all(resp.as_bytes());
                        if method != "HEAD" { let _ = writer.write_all(&sha_bytes); }
                    } else if path == bad_sha_route {
                        let bad = format!("{}  {archive_name}\n", "0".repeat(64));
                        let resp = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bad.len());
                        let _ = writer.write_all(resp.as_bytes());
                        if method != "HEAD" { let _ = writer.write_all(bad.as_bytes()); }
                    } else if path == archive_route {
                        let resp = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", archive_bytes.len());
                        let _ = writer.write_all(resp.as_bytes());
                        if method != "HEAD" { let _ = writer.write_all(&archive_bytes); }
                    } else {
                        let _ = writer.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    }
                }
            })
        };

        assert_eq!(resolve_latest_tag(&base).unwrap(), tag);

        let install_bin = work.path().join("bin");
        fs::create_dir(&install_bin).unwrap();
        let target_exe = install_bin.join("aurora-wm");
        fs::write(&target_exe, b"old-wm").unwrap();
        fs::write(install_bin.join("aurora-files"), b"old-files").unwrap();

        let (tx, _rx) = mpsc::channel();
        // Tampered checksum must fail and leave target untouched.
        let bad_release = ReleaseInfo {
            tag: tag.into(),
            arch,
            newer: true,
            archive_name: archive_name.clone(),
            archive_url: format!("{base}{archive_route}"),
            sha256_url: format!("{base}{bad_sha_route}"),
            target_exe: target_exe.clone(),
            needs_elevation: false,
        };
        assert!(perform_update(&bad_release, &tx).is_err());
        assert_eq!(fs::read(&target_exe).unwrap(), b"old-wm");

        // Valid checksum replaces both aurora-wm and aurora-files atomically.
        let good_release = ReleaseInfo {
            sha256_url: format!("{base}{sha_route}"),
            ..bad_release
        };
        assert_eq!(perform_update(&good_release, &tx).unwrap(), tag);
        assert_eq!(fs::read(&target_exe).unwrap(), wm_elf);
        assert_eq!(fs::read(install_bin.join("aurora-files")).unwrap(), files_elf);

        let _ = server.join();
    }
}
