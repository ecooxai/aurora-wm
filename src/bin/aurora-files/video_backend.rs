//! Decode local video with the same FFmpeg tools Aurora uses for recording.
//! A single worker owns the child processes. The UI only exchanges commands
//! and one replaceable frame; seek generations keep stale pictures off screen.

use std::env;
use std::fs;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::fs::PermissionsExt;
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

#[derive(Clone, Copy)]
struct Request {
    full_hd: bool,
    generation: u64,
    position: i64,
    paused: bool,
}

struct State {
    request: Request,
    stopped: bool,
    external_hold: bool,
    decoding: bool,
    ended: bool,
    position: i64,
    duration: Option<i64>,
    size: Option<(u32, u32)>,
    frame: Option<VideoFrame>,
    serial: u64,
    error: Option<String>,
    audio_warning: Option<String>,
}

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
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                request: Request {
                    full_hd: false,
                    generation: 0,
                    position: 0,
                    paused: false,
                },
                stopped: false,
                external_hold: false,
                decoding: false,
                ended: false,
                position: 0,
                duration: None,
                size: None,
                frame: None,
                serial: 0,
                error: None,
                audio_warning: None,
            }),
            changed: Condvar::new(),
        });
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
    pub fn size(&self) -> Option<(u32, u32)> {
        self.shared.lock().size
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

    /// Upgrade once when the native viewport needs finer source detail.
    /// A smaller viewport keeps the decoded tier and the existing A/V clock.
    pub fn request_full_hd(&mut self) {
        let mut s = self.shared.lock();
        let Some(size) = s.size else { return };
        if s.request.full_hd || bounded_frame(size, false) == bounded_frame(size, true) {
            return;
        }
        s.request.full_hd = true;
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
    source: (u32, u32),
    frame: (u16, u16),
    fps_milli: u32,
    duration: Option<i64>,
    audio: bool,
}

fn rational(value: &str, sep: char) -> Option<f64> {
    let (a, b) = value.split_once(sep)?;
    let r = a.parse::<f64>().ok()? / b.parse::<f64>().ok()?;
    (r.is_finite() && r > 0.0).then_some(r)
}

fn parse_info(text: &str) -> Result<MediaInfo, String> {
    let mut video = None;
    let mut audio = false;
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
            continue;
        }
        if field("codec_type") == Some("audio") {
            audio = true;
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
        let rot = field("rotation")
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
        video = Some((index, size, (fps * 1000.).round() as u32));
        duration = field("duration").and_then(seconds).or(duration);
    }
    let (stream, source, fps_milli) = video.ok_or_else(|| {
        "FFmpeg found no playable video stream. Open the file in an external player.".to_owned()
    })?;
    let frame = bounded_frame(source, false);
    Ok(MediaInfo {
        stream,
        source,
        frame,
        fps_milli,
        duration,
        audio,
    })
}

fn bounded_frame(source: (u32, u32), full_hd: bool) -> (u16, u16) {
    let (long, short) = if full_hd {
        (1920.0, 1080.0)
    } else {
        (1280.0, 720.0)
    };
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
        "stream=index,codec_type,width,height,sample_aspect_ratio,avg_frame_rate,duration:stream_side_data=rotation:stream_disposition=attached_pic:format=duration",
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
            return parse_info(&String::from_utf8_lossy(&data)).map(Some);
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
    let sinks = if info.audio {
        audio_sinks()
    } else {
        Vec::new()
    };
    let mut sink_index = 0;
    {
        let mut s = shared.lock();
        s.size = Some(info.source);
        s.duration = info.duration;
        if info.audio && sinks.is_empty() {
            s.audio_warning = Some("Audio output unavailable. Playing video silently.".into());
        }
    }
    let mut previous_spawn = None;
    loop {
        // Coalesce scrub requests and use only the position current at launch.
        if let Some(t) = previous_spawn {
            let elapsed = Instant::now().saturating_duration_since(t);
            if elapsed < Duration::from_millis(75) {
                thread::sleep(Duration::from_millis(75) - elapsed);
            }
        }
        let request = {
            let mut s = shared.lock();
            while s.external_hold && !s.stopped {
                s = shared.changed.wait(s).unwrap_or_else(|e| e.into_inner());
            }
            if s.stopped {
                return Ok(());
            }
            // Serialize decoder launch with the external player's hold request.
            s.decoding = true;
            s.request
        };
        let sink = if request.paused {
            None
        } else {
            sinks.get(sink_index).copied()
        };
        previous_spawn = Some(Instant::now());
        let decoded = decode(path, ffmpeg, &info, sink, request, shared);
        // decode's OwnedChild has now finished or has been killed and reaped.
        shared.lock().decoding = false;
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
    shared: &Shared,
) -> Result<ResultKind, String> {
    let (w, h) = if request.full_hd {
        bounded_frame(info.source, true)
    } else {
        info.frame
    };
    let frame_ms = 1_000_000.0 / f64::from(info.fps_milli);
    let start = request.position.min(
        info.duration
            .map_or(i64::MAX, |d| (d - frame_ms.ceil() as i64 - 1).max(0)),
    );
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
    if start > 0 {
        cmd.arg("-ss").arg(format!("{:.3}", start as f64 / 1000.));
    }
    if !request.paused {
        cmd.arg("-re");
    }
    cmd.arg("-i")
        .arg(path)
        .arg("-map")
        .arg(format!("0:{}", info.stream))
        .args(["-an", "-sn", "-dn", "-vf"])
        .arg(format!(
            "fps={}/1000:start_time=0,scale={w}:{h}:flags=fast_bilinear,setsar=1",
            info.fps_milli
        ))
        .args(["-pix_fmt", "bgr0", "-threads:v", "1"]);
    if request.paused {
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
                s.serial = s.serial.wrapping_add(1);
                let serial = s.serial;
                // The fps filter produces a known CFR timebase, including
                // VFR inputs. Move time only when a full frame is available.
                let ms = start + (n as f64 * frame_ms).round() as i64;
                s.position = ms.min(info.duration.unwrap_or(i64::MAX));
                let old = s.frame.replace(VideoFrame {
                    serial,
                    width: w,
                    height: h,
                    pixels: frame,
                });
                drop(s);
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
    fn portrait_sar_and_attached_cover() {
        let s = "stream|index=0|codec_type=video|width=32|height=32|disposition:attached_pic=1\nstream|index=1|codec_type=video|width=720|height=576|sample_aspect_ratio=16:15|avg_frame_rate=25/1|disposition:attached_pic=0|side_data|rotation=-90\nstream|codec_type=audio\nformat|duration=12.345";
        let m = parse_info(s).unwrap();
        assert_eq!(
            (m.stream, m.source, m.duration, m.audio),
            (1, (576, 768), Some(12345), true)
        );
    }
    #[test]
    fn caps_large_frames_and_frame_rate() {
        let m = parse_info(
            "stream|index=0|codec_type=video|width=3840|height=2160|avg_frame_rate=60000/1001",
        )
        .unwrap();
        assert_eq!((m.frame, m.fps_milli), ((1280, 720), 30000));
        assert_eq!(bounded_frame(m.source, true), (1920, 1080));
        assert_eq!(bounded_frame((180, 320), true), (180, 320));
        assert!(!m.audio);
    }
}
