//! Decode local video with the same FFmpeg tools Aurora uses for recording.
//! A single worker owns the child processes. The UI only exchanges commands
//! and one replaceable frame; seek generations keep stale pictures off screen.

use std::env;
use std::fs;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const MAX_DIAGNOSTIC: usize = 4096;

pub struct VideoFrame {
    pub serial: u64,
    pub width: u16,
    pub height: u16,
    /// Tightly packed little-endian BGR0, with rows ordered top to bottom.
    pub pixels: Vec<u8>,
}

#[derive(Clone, Copy, Default)]
struct Request {
    full_hd: bool,
    generation: u64,
    position: i64,
    paused: bool,
}

/// The decoder finishes at most one in-flight scrub frame, then takes only the
/// newest target. Reversing direction invalidates frames from the previous pass.
struct Scrub {
    origin: i64,
    target: i64,
    direction: i8,
    dispatched: Option<i64>,
}

#[derive(Default)]
struct State {
    request: Request,
    stopped: bool,
    scrub: Option<Scrub>,
    external_hold: bool,
    decoding: bool,
    ended: bool,
    position: i64,
    duration: Option<i64>,
    details: Option<Arc<VideoDetails>>,
    frame: Option<VideoFrame>,
    serial: u64,
    error: Option<String>,
    audio_warning: Option<String>,
}

impl State {
    fn publish(&mut self, width: u16, height: u16, pixels: Vec<u8>) -> Option<VideoFrame> {
        self.serial = self.serial.wrapping_add(1);
        self.frame.replace(VideoFrame { serial: self.serial, width, height, pixels })
    }
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn active(&self, generation: u64) -> bool {
        let s = self.lock();
        !s.stopped && s.request.generation == generation
    }
}

pub struct VideoBackend {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl VideoBackend {
    pub fn open(path: &Path) -> Result<Self, String> {
        let ffmpeg = executable("ffmpeg")?;
        let ffprobe = executable("ffprobe")?;
        let path = path.to_owned();
        let shared = Arc::new(Shared::default());
        let control = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("aurora-video".into())
            .spawn(move || {
                if let Err(error) = playback(&path, &ffmpeg, &ffprobe, &control) {
                    let mut s = control.lock();
                    if !s.stopped {
                        s.error = Some(error);
                    }
                }
            })
            .map_err(|e| format!("Cannot start video decoding: {e}"))?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    pub fn duration_ms(&self) -> Option<i64> {
        self.shared.lock().duration
    }
    pub fn time_ms(&self) -> i64 {
        self.shared.lock().position
    }
    pub fn details(&self) -> Option<Arc<VideoDetails>> {
        self.shared.lock().details.clone()
    }
    pub fn take_frame(&mut self) -> Option<VideoFrame> {
        self.shared.lock().frame.take()
    }
    pub fn failed(&self) -> bool {
        self.shared.lock().error.is_some()
    }
    pub fn error(&self) -> Option<String> {
        self.shared.lock().error.clone()
    }
    pub fn audio_warning(&self) -> Option<String> {
        self.shared.lock().audio_warning.clone()
    }

    pub fn paused(&self) -> bool {
        let s = self.shared.lock();
        s.request.paused || s.ended
    }

    fn request(&self, s: &mut State, position: i64, paused: bool) {
        let position = position.clamp(0, s.duration.unwrap_or(i64::MAX));
        s.request = Request {
            full_hd: s.request.full_hd,
            generation: s.request.generation.wrapping_add(1),
            position,
            paused,
        };
        s.scrub = None;
        s.frame = None;
        s.position = position;
        s.ended = false;
        self.shared.changed.notify_one();
    }

    pub fn seek_ms(&mut self, position: i64) {
        let mut s = self.shared.lock();
        let paused = s.request.paused || s.ended;
        self.request(&mut s, position, paused);
    }

    pub fn scrub_ms(&mut self, position: i64) {
        let mut s = self.shared.lock();
        let target = position.clamp(0, s.duration.unwrap_or(i64::MAX));
        if let Some(scrub) = &mut s.scrub {
            if target == scrub.target { return; }
            let direction = (target - scrub.target).signum() as i8;
            let reversed = scrub.direction != 0 && scrub.direction != direction;
            scrub.target = target;
            scrub.direction = direction;
            if reversed {
                scrub.dispatched = None;
                s.request.generation = s.request.generation.wrapping_add(1);
                s.frame = None;
            }
        } else {
            let origin = s.position;
            let paused = s.request.paused || s.ended;
            self.request(&mut s, target, paused);
            s.scrub = Some(Scrub { origin, target, direction: 0, dispatched: None });
        }
        s.position = target;
        self.shared.changed.notify_one();
    }

    pub fn cancel_scrub(&mut self) {
        let mut s = self.shared.lock();
        if let Some(scrub) = s.scrub.take() {
            let paused = s.request.paused;
            self.request(&mut s, scrub.origin, paused);
        }
    }

    /// Upgrade once when the native viewport needs finer source detail.
    /// A smaller viewport keeps the decoded tier and the existing A/V clock.
    pub fn request_full_hd(&mut self) {
        let mut s = self.shared.lock();
        let Some(size) = s.details.as_ref().map(|d| d.presentation) else { return };
        if s.request.full_hd || bounded_frame(size, false) == bounded_frame(size, true) {
            return;
        }
        s.request.full_hd = true;
        if s.scrub.is_some() { return; }
        s.request.generation = s.request.generation.wrapping_add(1);
        s.request.position = s.position;
        s.request.paused |= s.ended;
        s.frame = None;
        self.shared.changed.notify_one();
    }

    /// Stop this generation while keeping its position, pause state and displayed frame.
    /// The UI continues dispatching X events while the worker reaps its child.
    pub fn hold_for_external(&mut self) {
        let mut s = self.shared.lock();
        s.scrub = None;
        s.external_hold = true;
        s.request.generation = s.request.generation.wrapping_add(1);
        s.request.position = s.position;
        s.request.paused |= s.ended;
        self.shared.changed.notify_one();
    }

    pub fn external_ready(&self) -> bool {
        !self.shared.lock().decoding
    }

    pub fn cancel_external(&mut self) {
        self.shared.lock().external_hold = false;
        self.shared.changed.notify_one();
    }

    pub fn toggle_pause(&mut self) {
        let mut s = self.shared.lock();
        let position = if s.ended { 0 } else { s.position };
        let paused = !s.ended && !s.request.paused;
        self.request(&mut s, position, paused);
    }
}

impl Drop for VideoBackend {
    fn drop(&mut self) {
        self.shared.lock().stopped = true;
        self.shared.changed.notify_one();
        // The worker owns the child and its pipes, including kill/reap during
        // cancellation. Detaching here keeps process teardown off the UI.
        self.thread.take();
    }
}

fn executable(name: &str) -> Result<PathBuf, String> {
    let path = env::var_os("PATH").unwrap_or_default();
    for directory in env::split_paths(&path) {
        let program = directory.join(name);
        if fs::metadata(&program).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        {
            return Ok(program);
        }
    }
    Err(format!(
        "Install FFmpeg with {name} for embedded video, or open the file in an external player."
    ))
}

fn media_command(program: &Path) -> Command {
    let parent = std::process::id() as libc::pid_t;
    let mut cmd = Command::new(program);
    // A whole-app exit can stop the UI and its worker simultaneously. Linux
    // also ends the process owned by this worker if that happens mid-decode.
    unsafe {
        cmd.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                return Err(io::Error::last_os_error());
            }
            if libc::getppid() != parent {
                libc::_exit(125);
            }
            Ok(())
        });
    }
    cmd
}

struct OwnedChild(Child);

impl Drop for OwnedChild {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
        }
        let _ = self.0.wait();
    }
}

fn nonblocking(fd: RawFd) -> io::Result<()> {
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn wait_read(fd: RawFd, ms: i32) {
    let mut poll = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    unsafe {
        libc::poll(&mut poll, 1, ms);
    }
}

fn drain(reader: &mut impl Read, output: &mut Vec<u8>, limit: usize) {
    let mut buf = [0u8; 2048];
    // Bound each pass so even a verbose or malformed input remains cancellable.
    for _ in 0..16 {
        match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => output.extend_from_slice(&buf[..n.min(limit.saturating_sub(output.len()))]),
        }
    }
}

struct MediaInfo {
    stream: usize,
    video_duration: Option<i64>,
    details: Arc<VideoDetails>,
    frame: (u16, u16),
    fps_milli: u32,
    duration: Option<i64>,
}

pub struct VideoDetails {
    pub encoded: (u32, u32),
    /// Source dimensions after sample-aspect and display rotation correction.
    pub presentation: (u32, u32),
    pub file_size: Option<u64>,
    pub format: String,
    pub video: StreamDetails,
    pub audio: Option<StreamDetails>,
}

pub struct StreamDetails {
    codec: Option<String>,
    bit_rate: Option<u64>,
}

impl StreamDetails {
    fn from_probe(codec: Option<&str>, rate: Option<&str>, track_rate: Option<&str>) -> Self {
        let codec = codec.filter(|name| !matches!(*name, "" | "unknown" | "N/A"))
            .map(str::to_owned);
        let bit_rate = [rate, track_rate].into_iter().flatten()
            .filter_map(|v| v.parse::<u64>().ok()).find(|&r| r > 0);
        Self { codec, bit_rate }
    }

    pub fn label(&self, compact: bool) -> String {
        let codec = self.codec.as_deref().unwrap_or("unknown codec");
        let rate = match self.bit_rate {
            Some(n) if n >= 1_000_000 => format!("{:.2} Mb/s", n as f64 / 1e6),
            Some(n) if n >= 1_000 => format!("{:.0} kb/s", n as f64 / 1e3),
            Some(n) => format!("{n} b/s"),
            None if compact => "rate n/a".into(),
            None => "bitrate unknown".into(),
        };
        format!("{codec} · {rate}")
    }
}

fn rational(value: &str, sep: char) -> Option<f64> {
    let (a, b) = value.split_once(sep)?;
    let r = a.parse::<f64>().ok()? / b.parse::<f64>().ok()?;
    (r.is_finite() && r > 0.0).then_some(r)
}

/// ffprobe reports several demuxer aliases for ISO base media and for
/// Matroska/WebM. Use a known major brand when available, never a filename.
fn container_format(name: Option<&str>, brand: Option<&str>) -> String {
    match name.unwrap_or("") {
        "" | "N/A" => "Unknown format".into(),
        "matroska,webm" => "Matroska/WebM".into(),
        name if name.split(',').any(|s| s == "mp4") => {
            let brand = brand.unwrap_or("").trim().to_ascii_lowercase();
            match brand.as_str() {
                "qt" => "MOV",
                "mjp2" | "mj2s" => "MJ2",
                "m4a" => "M4A",
                "m4v" => "M4V",
                s if s.starts_with("3g2") => "3G2",
                s if s.starts_with("3g") => "3GP",
                s if s.starts_with("iso") || s.starts_with("mp4") || matches!(s, "avc1" | "dash" | "msnv") => "MP4",
                _ => "MOV/MP4",
            }.into()
        }
        other => other.replace(',', "/").to_ascii_uppercase(),
    }
}

/// Read EBML header elements only. The two containers share FFmpeg's
/// demuxer; the standardized DocType identifies even a renamed file.
fn ebml_doctype(mut bytes: &[u8]) -> Option<&'static str> {
    fn vint(bytes: &mut &[u8], id: bool) -> Option<u64> {
        let n = bytes.first()?.leading_zeros() as usize + 1;
        if n > if id { 4 } else { 8 } { return None; }
        let (prefix, rest) = bytes.split_at_checked(n)?;
        let mut value = u64::from(if id { prefix[0] } else { prefix[0] ^ (1 << (8 - n)) });
        for &b in &prefix[1..] { value = (value << 8) | u64::from(b); }
        *bytes = rest;
        Some(value)
    }
    if vint(&mut bytes, true)? != 0x1a45dfa3 { return None; }
    let header_size = usize::try_from(vint(&mut bytes, false)?).ok()?;
    bytes = bytes.get(..header_size)?;
    while !bytes.is_empty() {
        let id = vint(&mut bytes, true)?;
        let len = usize::try_from(vint(&mut bytes, false)?).ok()?;
        let (value, rest) = bytes.split_at_checked(len)?;
        if id == 0x4282 {
            return match value { b"webm" => Some("WebM"), b"matroska" => Some("Matroska"), _ => None };
        }
        bytes = rest;
    }
    None
}

fn local_ebml_doctype(path: &Path) -> Option<&'static str> {
    let file = fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path).ok()?;
    if !file.metadata().ok()?.is_file() { return None; }
    let mut header = Vec::new();
    file.take(4096).read_to_end(&mut header).ok()?;
    ebml_doctype(&header)
}

fn parse_info(text: &str, path: Option<&Path>) -> Result<MediaInfo, String> {
    let mut video = None;
    let mut video_duration = None;
    let mut audio = None;
    let mut file_size = None;
    let mut format = container_format(None, None);
    let mut duration = None;
    let seconds = |s: &str| {
        s.parse::<f64>()
            .ok()
            .filter(|t| t.is_finite() && *t > 0.0)
            .map(|t| (t * 1000.0).round() as i64)
    };
    for line in text.lines() {
        let field = |key: &str| {
            line.split('|')
                .filter_map(|f| f.split_once('='))
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v)
        };
        if line.starts_with("format|") {
            duration = field("duration").and_then(seconds).or(duration);
            file_size = field("size").and_then(|s| s.parse().ok());
            format = container_format(field("format_name"), field("tag:major_brand"));
            if format == "Matroska/WebM" {
                if let Some(name) = path.and_then(local_ebml_doctype) { format = name.into(); }
            }
            continue;
        }
        let stream_details = || StreamDetails::from_probe(
            field("codec_name"), field("bit_rate"), field("tag:BPS").or_else(|| field("tag:BPS-eng"))
        );
        // The playback command maps 0:a:0; report that same stream.
        if audio.is_none() && field("codec_type") == Some("audio") {
            audio = Some(stream_details());
        }
        if video.is_some()
            || field("codec_type") != Some("video")
            || field("disposition:attached_pic") == Some("1")
        {
            continue;
        }
        let index = field("index").and_then(|s| s.parse::<usize>().ok());
        let w = field("width").and_then(|s| s.parse::<u32>().ok());
        let h = field("height").and_then(|s| s.parse::<u32>().ok());
        let (Some(index), Some(w), Some(h)) = (index, w, h) else {
            continue;
        };
        if w == 0 || h == 0 {
            continue;
        }
        let sar = field("sample_aspect_ratio")
            .and_then(|s| rational(s, ':'))
            .unwrap_or(1.);
        let mut size = (
            (f64::from(w) * sar).round().clamp(1., u32::MAX as f64) as u32,
            h,
        );
        // Compact ffprobe uses a bare name on older releases and a qualified
        // display-matrix field on newer releases.
        let rot = line.split('|').filter_map(|f| f.split_once('='))
            .find(|(key, _)| key.rsplit(':').next() == Some("rotation"))
            .map(|(_, angle)| angle)
            .or_else(|| field("tag:rotate"))
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(0)
            .rem_euclid(360);
        if rot == 90 || rot == 270 {
            size = (size.1, size.0);
        }
        let fps = field("avg_frame_rate")
            .and_then(|s| rational(s, '/'))
            .unwrap_or(25.)
            .clamp(1., 30.);
        video = Some((index, (w, h), size, (fps * 1000.).round() as u32,
                      stream_details()));
        video_duration = field("duration").and_then(seconds);
        duration = video_duration.or(duration);
    }
    let (stream, encoded, presentation, fps_milli, video) = video.ok_or_else(|| {
        "FFmpeg found no playable video stream. Open the file in an external player.".to_owned()
    })?;
    let frame = bounded_frame(presentation, false);
    Ok(MediaInfo {
        stream,
        video_duration,
        details: Arc::new(VideoDetails { encoded, presentation, file_size, format, video, audio }),
        frame,
        fps_milli,
        duration,
    })
}

fn bounded_frame(source: (u32, u32), full_hd: bool) -> (u16, u16) {
    let (long, short) = if full_hd {
        (1920.0, 1080.0)
    } else {
        (1280.0, 720.0)
    };
    fit_frame(source, long, short)
}

fn fit_frame(source: (u32, u32), long: f64, short: f64) -> (u16, u16) {
    let (w, h) = (f64::from(source.0), f64::from(source.1));
    let ratio = 1.0_f64
        .min(long / w.max(h))
        .min((long * short / (w * h)).sqrt());
    (
        (w * ratio).round().max(1.) as u16,
        (h * ratio).round().max(1.) as u16,
    )
}

fn inspect(tool: &Path, path: &Path, shared: &Shared) -> Result<Option<MediaInfo>, String> {
    let mut child=OwnedChild(media_command(tool).args(["-v","error","-show_entries",
        "stream=index,codec_type,codec_name,bit_rate,width,height,sample_aspect_ratio,avg_frame_rate,duration:stream_side_data=rotation:stream_tags=BPS,BPS-eng,rotate:stream_disposition=attached_pic:format=format_name,duration,size:format_tags=major_brand",
        "-of","compact=p=1:nk=0","-i"]).arg(path).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn().map_err(|e|format!("Cannot start ffprobe: {e}"))?);
    let mut out = child.0.stdout.take().expect("piped ffprobe output");
    nonblocking(out.as_raw_fd()).map_err(|e| e.to_string())?;
    let mut data = Vec::new();
    let start = Instant::now();
    loop {
        if shared.lock().stopped {
            return Ok(None);
        }
        drain(&mut out, &mut data, 65536);
        if let Some(status) = child.0.try_wait().map_err(|e| e.to_string())? {
            if !status.success() {
                return Err(
                    "FFmpeg could not read this media file. Open it in an external player.".into(),
                );
            }
            drain(&mut out, &mut data, 65536);
            return parse_info(&String::from_utf8_lossy(&data), Some(path)).map(Some);
        }
        if start.elapsed() > Duration::from_secs(6) {
            return Err("Timed out reading video metadata.".into());
        }
        wait_read(out.as_raw_fd(), 16);
    }
}

#[derive(Clone, Copy)]
enum Sink {
    Pulse,
    Alsa,
}

fn audio_sinks() -> Vec<Sink> {
    let mut sinks = Vec::new();
    let pulse = env::var_os("PULSE_SERVER").map_or_else(
        || {
            env::var_os("XDG_RUNTIME_DIR").map_or_else(
                || {
                    PathBuf::from(format!("/run/user/{}/pulse/native", unsafe {
                        libc::getuid()
                    }))
                    .exists()
                },
                |p| PathBuf::from(p).join("pulse/native").exists(),
            )
        },
        |v| {
            let s = v.to_string_lossy();
            s.strip_prefix("unix:")
                .map_or(!s.is_empty(), |p| Path::new(p).exists())
        },
    );
    if pulse {
        sinks.push(Sink::Pulse);
    }
    if env::var_os("ALSA_CONFIG_PATH").is_some()
        || Path::new("/etc/asound.conf").is_file()
        || env::var_os("HOME").is_some_and(|p| PathBuf::from(p).join(".asoundrc").is_file())
        || Path::new("/dev/snd").is_dir()
    {
        sinks.push(Sink::Alsa);
    }
    sinks
}

enum ResultKind {
    Complete,
    Superseded,
    DecodeError(String),
}

fn playback(path: &Path, ffmpeg: &Path, ffprobe: &Path, shared: &Shared) -> Result<(), String> {
    let Some(info) = inspect(ffprobe, path, shared)? else {
        return Ok(());
    };
    let sinks = if info.details.audio.is_some() {
        audio_sinks()
    } else {
        Vec::new()
    };
    let mut sink_index = 0;
    {
        let mut s = shared.lock();
        s.details = Some(Arc::clone(&info.details));
        s.duration = info.duration;
        if info.details.audio.is_some() && sinks.is_empty() {
            s.audio_warning = Some("Audio output unavailable. Playing video silently.".into());
        }
    }
    let mut last_preview: Option<Instant> = None;
    loop {
        let (request, preview) = {
            let mut s = shared.lock();
            loop {
                if s.stopped { return Ok(()); }
                if s.external_hold || s.scrub.as_ref().is_some_and(|p| p.dispatched == Some(p.target)) {
                    s = shared.changed.wait(s).unwrap_or_else(|e| e.into_inner());
                    continue;
                }
                let mut request = s.request;
                let preview = s.scrub.is_some();
                if let Some(scrub) = &mut s.scrub {
                    // Bound child starts while allowing a release to wake the
                    // worker and start accurate playback immediately.
                    let delay = last_preview.map_or(Duration::ZERO, |t|
                        Duration::from_millis(90).saturating_sub(t.elapsed()));
                    if !delay.is_zero() {
                        s = shared.changed.wait_timeout(s, delay).unwrap_or_else(|e| e.into_inner()).0;
                        continue;
                    }
                    request.position = scrub.target;
                    request.paused = true;
                    scrub.dispatched = Some(scrub.target);
                    last_preview = Some(Instant::now());
                } else {
                    last_preview = None;
                }
                s.decoding = true;
                break (request, preview);
            }
        };
        let endpoint = info.duration.is_some_and(|end| request.position >= end);
        let sink = if request.paused || endpoint { None } else { sinks.get(sink_index).copied() };
        let decoded = decode(path, ffmpeg, &info, sink, request, preview, shared);
        // The owned child has finished or was killed and reaped before another
        // decode can start. A failed preview remains recoverable on release.
        shared.lock().decoding = false;
        if preview { continue; }
        match decoded? {
            ResultKind::Superseded => continue,
            ResultKind::DecodeError(_) if sink.is_some() => {
                let mut s = shared.lock();
                if s.request.generation == request.generation {
                    s.request.position = s.position;
                }
                sink_index += 1;
                if sink_index == sinks.len() {
                    s.audio_warning =
                        Some("Audio output unavailable. Playing video silently.".into());
                }
                continue;
            }
            ResultKind::DecodeError(reason) => return Err(reason),
            ResultKind::Complete => {
                let mut s = shared.lock();
                if s.request.generation != request.generation {
                    continue;
                }
                if !request.paused {
                    s.ended = true;
                    if let Some(end) = s.duration {
                        s.position = end;
                    }
                }
                while !s.stopped && s.request.generation == request.generation {
                    s = shared.changed.wait(s).unwrap_or_else(|e| e.into_inner());
                }
                if s.stopped {
                    return Ok(());
                }
            }
        }
    }
}

fn decode(
    path: &Path,
    ffmpeg: &Path,
    info: &MediaInfo,
    sink: Option<Sink>,
    request: Request,
    preview: bool,
    shared: &Shared,
) -> Result<ResultKind, String> {
    let (w, h) = if preview {
        fit_frame(info.details.presentation, 640., 360.)
    } else if request.full_hd {
        bounded_frame(info.details.presentation, true)
    } else {
        info.frame
    };
    let frame_ms = 1_000_000.0 / f64::from(info.fps_milli);
    // A container may include a long audio tail or a variable-duration last
    // picture. Starting an accurate seek at EOF can produce zero video frames.
    // In this case seek to the preceding keyframe and retain only the last
    // decoded picture. No frame queue or audio output is needed for the endpoint.
    let end = info.video_duration.or(info.duration);
    let tail = info.duration.is_some_and(|d| request.position >= d)
        || (request.paused && end.is_some_and(|d| request.position >= d));
    let start = if tail {
        end.unwrap_or(request.position).saturating_sub(1).max(0)
    } else {
        request.position.min(info.duration.map_or(i64::MAX,
            |d| (d - frame_ms.ceil() as i64 - 1).max(0)))
    };
    let mut cmd = media_command(ffmpeg);
    cmd.args([
        "-nostdin",
        "-hide_banner",
        "-loglevel",
        "error",
        "-threads",
        "2",
        "-filter_threads",
        "1",
    ]);
    if tail { cmd.arg("-noaccurate_seek"); }
    if start > 0 {
        cmd.arg("-ss").arg(format!("{:.3}", start as f64 / 1000.));
    }
    if !request.paused && !tail {
        cmd.arg("-re");
    }
    let resize = format!("scale={w}:{h}:flags=fast_bilinear,setsar=1");
    let filter = if preview || tail { resize } else {
        format!("fps={}/1000:start_time=0,{resize}", info.fps_milli)
    };
    cmd.arg("-i")
        .arg(path)
        .arg("-map")
        .arg(format!("0:{}", info.stream))
        .args(["-an", "-sn", "-dn", "-vf"])
        .arg(filter)
        .args(["-pix_fmt", "bgr0", "-threads:v", "1"]);
    if tail {
        cmd.args(["-fps_mode", "passthrough"]);
    } else if request.paused {
        cmd.args(["-frames:v", "1"]);
    }
    cmd.args(["-f", "rawvideo", "pipe:1"]);
    if let Some(sink) = sink {
        cmd.args([
            "-map",
            "0:a:0",
            "-vn",
            "-sn",
            "-dn",
            "-ac",
            "2",
            "-ar",
            "48000",
            "-c:a",
            "pcm_s16le",
        ]);
        match sink {
            Sink::Pulse => {
                cmd.args([
                    "-f",
                    "pulse",
                    "-name",
                    "Aurora Files",
                    "-buffer_duration",
                    "80",
                    "Aurora Files",
                ]);
            }
            Sink::Alsa => {
                cmd.args(["-f", "alsa", "default"]);
            }
        }
    }
    let mut child = OwnedChild(
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Cannot start FFmpeg video decoding: {e}"))?,
    );
    let mut out = child.0.stdout.take().expect("piped FFmpeg frames");
    let mut err = child.0.stderr.take().expect("piped FFmpeg errors");
    nonblocking(out.as_raw_fd())
        .and_then(|_| nonblocking(err.as_raw_fd()))
        .map_err(|e| e.to_string())?;
    // Normal-user pipe quotas vary. The default remains functional when the
    // kernel declines a larger transfer buffer.
    unsafe {
        libc::fcntl(out.as_raw_fd(), libc::F_SETPIPE_SZ, 1024 * 1024);
    }
    let len = usize::from(w) * usize::from(h) * 4;
    let mut frame = vec![0; len];
    let mut last_picture = Vec::new();
    let mut offset = 0;
    let mut n: u64 = 0;
    let mut diag = Vec::new();
    let mut last_bytes = Instant::now();
    let mut first_frame_at = None;
    loop {
        if !shared.active(request.generation) {
            return Ok(ResultKind::Superseded);
        }
        drain(&mut err, &mut diag, MAX_DIAGNOSTIC);
        match out.read(&mut frame[offset..]) {
            Ok(0) => {
                if let Some(status) = child.0.try_wait().map_err(|e| e.to_string())? {
                    drain(&mut err, &mut diag, MAX_DIAGNOSTIC);
                    if status.success() && n > 0 && offset == 0 {
                        if tail {
                            let mut s = shared.lock();
                            if s.stopped || s.request.generation != request.generation {
                                return Ok(ResultKind::Superseded);
                            }
                            s.publish(w, h, last_picture);
                            if !preview { s.position = request.position; }
                        }
                        return Ok(ResultKind::Complete);
                    }
                    let message = String::from_utf8_lossy(&diag);
                    let reason = message
                        .lines()
                        .find(|s| !s.trim().is_empty())
                        .unwrap_or("No complete video frame was decoded.");
                    return Ok(ResultKind::DecodeError(format!(
                        "FFmpeg could not play this video: {reason}"
                    )));
                }
                thread::sleep(Duration::from_millis(10));
            }
            Ok(count) => {
                last_bytes = Instant::now();
                offset += count;
                if offset != len {
                    continue;
                }
                if tail {
                    std::mem::swap(&mut last_picture, &mut frame);
                    if frame.is_empty() { frame.resize(len, 0); }
                    offset = 0;
                    n += 1;
                    continue;
                }
                // FFmpeg can read ahead even with -re. Hold a completed frame
                // until its normalized PTS, while immediately honoring seeks.
                let origin = *first_frame_at.get_or_insert_with(Instant::now);
                let due = origin + Duration::from_secs_f64(n as f64 * frame_ms / 1000.0);
                let mut s = shared.lock();
                while !s.stopped && s.request.generation == request.generation {
                    let delay = due.saturating_duration_since(Instant::now());
                    if delay.is_zero() {
                        break;
                    }
                    s = shared
                        .changed
                        .wait_timeout(s, delay)
                        .unwrap_or_else(|e| e.into_inner())
                        .0;
                }
                if s.request.generation != request.generation || s.stopped {
                    return Ok(ResultKind::Superseded);
                }
                // The fps filter produces a known CFR timebase, including
                // VFR inputs. Move time only when a full frame is available.
                let ms = start + (n as f64 * frame_ms).round() as i64;
                if !preview { s.position = ms.min(info.duration.unwrap_or(i64::MAX)); }
                let old = s.publish(w, h, frame);
                drop(s);
                if preview { return Ok(ResultKind::Complete); }
                n += 1;
                offset = 0;
                frame = old.map_or_else(|| vec![0; len], |f| f.pixels);
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => wait_read(out.as_raw_fd(), 14),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("Reading FFmpeg video failed: {e}")),
        }
        if last_bytes.elapsed() > Duration::from_secs(12) {
            return Ok(ResultKind::DecodeError(
                "FFmpeg stopped delivering video frames.".into(),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scrub_coalesces_motion_and_release_preserves_playback_state() {
        for paused in [false, true] {
            let mut backend = VideoBackend { shared: Arc::new(Shared::default()), thread: None };
            if paused { backend.toggle_pause(); }
            backend.seek_ms(50);
            backend.scrub_ms(100);
            let first = backend.shared.lock().request.generation;
            backend.scrub_ms(200);
            backend.scrub_ms(300);
            assert_eq!(backend.shared.lock().request.generation, first);
            backend.scrub_ms(150);
            assert_ne!(backend.shared.lock().request.generation, first);
            backend.seek_ms(170);
            assert_eq!((backend.time_ms(), backend.paused()), (170, paused));
            assert!(backend.shared.lock().scrub.is_none());
            backend.scrub_ms(500);
            backend.cancel_scrub();
            assert_eq!((backend.time_ms(), backend.paused()), (170, paused));
        }
    }

    #[test]
    fn portrait_sar_and_attached_cover() {
        let s = "stream|index=0|codec_type=video|width=32|height=32|disposition:attached_pic=1\nstream|index=1|codec_type=video|width=720|height=576|sample_aspect_ratio=16:15|avg_frame_rate=25/1|disposition:attached_pic=0|side_data|rotation=-90\nstream|codec_type=audio\nformat|duration=12.345";
        let m = parse_info(s, None).unwrap();
        assert_eq!(
            (m.stream, m.details.presentation, m.duration, m.details.audio.is_some()),
            (1, (576, 768), Some(12345), true)
        );
    }
    #[test]
    fn reports_selected_streams_and_keeps_container_rate_separate() {
        let s = concat!(
            "stream|index=0|codec_type=video|codec_name=mjpeg|width=32|height=32|disposition:attached_pic=1\n",
            "stream|index=1|codec_type=audio|codec_name=aac|bit_rate=128000\n",
            "stream|index=2|codec_type=video|codec_name=h264|width=720|height=576|sample_aspect_ratio=16:15|bit_rate=N/A|side_datum/display_matrix:rotation=-90\n",
            "stream|index=3|codec_type=audio|codec_name=opus|bit_rate=64000\n",
            "format|format_name=mov,mp4,m4a,3gp,3g2,mj2|size=1234567|bit_rate=3000000|tag:major_brand=isom\n",
        );
        let info = parse_info(s, None).unwrap();
        let d = &info.details;
        assert_eq!((info.stream, d.encoded, d.presentation), (2, (720, 576), (576, 768)));
        assert_eq!(d.file_size, Some(1_234_567));
        assert_eq!(d.format, "MP4");
        assert_eq!(container_format(Some("matroska,webm"), None), "Matroska/WebM");
        assert_eq!(container_format(Some("mov,mp4"), Some("qt  ")), "MOV");
        assert_eq!(d.video.label(false), "h264 · bitrate unknown");
        assert_eq!(d.video.label(true), "h264 · rate n/a");
        assert_eq!(d.audio.as_ref().unwrap().label(false), "aac · 128 kb/s");
    }

    #[test]
    fn ebml_header_identifies_matroska_and_webm_without_a_suffix() {
        let webm = b"\x1a\x45\xdf\xa3\x8b\x42\x86\x81\x01\x42\x82\x84webm";
        assert_eq!(ebml_doctype(webm), Some("WebM"));
        assert_eq!(ebml_doctype(b"\x1a\x45\xdf\xa3\x8b\x42\x82\x88matroska"), Some("Matroska"));
        assert_eq!(ebml_doctype(&webm[..webm.len()-1]), None);
        assert_eq!(ebml_doctype(b"unrelated webm"), None);
    }

    #[test]
    fn reports_video_rate_and_handles_absent_audio_or_invalid_fields() {
        let s = "stream|index=1|codec_type=video|width=1920|height=1080|bit_rate=2750000\nformat|size=N/A";
        let info = parse_info(s, None).unwrap();
        assert!(info.details.audio.is_none());
        assert_eq!(info.details.file_size, None);
        assert_eq!(info.details.video.label(false), "unknown codec · 2.75 Mb/s");
        assert_eq!(StreamDetails::from_probe(Some("aac"), Some("0"), None).bit_rate, None);
        assert_eq!(StreamDetails::from_probe(Some("aac"), Some("N/A"), Some("93000")).label(false),
                   "aac · 93 kb/s");
    }

    #[test]
    fn caps_large_frames_and_frame_rate() {
        let m = parse_info(
            "stream|index=0|codec_type=video|width=3840|height=2160|avg_frame_rate=60000/1001",
            None,
        )
        .unwrap();
        assert_eq!((m.frame, m.fps_milli), ((1280, 720), 30000));
        assert_eq!(bounded_frame(m.details.presentation, true), (1920, 1080));
        assert_eq!(bounded_frame((180, 320), true), (180, 320));
        assert!(m.details.audio.is_none());
    }
}
