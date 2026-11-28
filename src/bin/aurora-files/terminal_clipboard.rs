//! Run a single bounded clipboard transfer without blocking X events or PTY reads.
use super::term::MAX_PENDING_INPUT;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(2);
const READ_COMMANDS: &[(&str, &[&str])] = &[
    ("xclip", &["-selection", "clipboard", "-o", "-target", "UTF8_STRING"]),
    ("xclip", &["-selection", "clipboard", "-o"]),
    ("xsel", &["--clipboard", "--output"]),
];
const WRITE_COMMANDS: &[(&str, &[&str])] = &[
    ("xclip", &["-selection", "clipboard", "-i"]),
    ("xsel", &["--clipboard", "--input"]),
];

pub(super) enum ClipboardAction {
    Paste,
    Copy(Arc<str>),
}

pub(super) enum Completion {
    Copied,
    Paste(String),
}

type TransferResult = Result<Completion, &'static str>;

pub(super) struct ClipboardTask {
    cancel: Arc<AtomicBool>,
    completion: mpsc::Receiver<TransferResult>,
    thread: Option<JoinHandle<()>>,
}

impl ClipboardTask {
    pub(super) fn start(action: ClipboardAction) -> io::Result<Self> {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        let (sender, completion) = mpsc::sync_channel(1);
        let thread = thread::Builder::new().name("terminal-clipboard".into()).spawn(move || {
            let _ = sender.send(transfer(action, &flag));
        })?;
        Ok(Self { cancel, completion, thread: Some(thread) })
    }

    pub(super) fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }

    pub(super) fn poll(&self) -> Option<TransferResult> {
        match self.completion.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("Clipboard helper stopped")),
        }
    }
}

impl Drop for ClipboardTask {
    fn drop(&mut self) {
        self.cancel();
        // During normal operation the worker sent its completion before this
        // point. On window close, finish killing and reaping its helper.
        if let Some(worker) = self.thread.take() { let _ = worker.join(); }
    }
}

enum AttemptError { Failed, Stop(&'static str) }

fn nonblocking(pipe: &impl AsRawFd) -> io::Result<()> {
    let fd = pipe.as_raw_fd();
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        Err(io::Error::last_os_error())
    } else { Ok(()) }
}

fn transfer(action: ClipboardAction, cancel: &AtomicBool) -> TransferResult {
    let commands = match action { ClipboardAction::Paste => READ_COMMANDS, ClipboardAction::Copy(_) => WRITE_COMMANDS };
    let end = Instant::now() + TIMEOUT;
    for &(program, args) in commands {
        check_deadline(cancel, end)?;
        let reading = matches!(action, ClipboardAction::Paste);
        let child = Command::new(program).args(args).process_group(0)
            .stdin(if reading { Stdio::null() } else { Stdio::piped() })
            .stdout(if reading { Stdio::piped() } else { Stdio::null() })
            .stderr(Stdio::null()).spawn();
        let Ok(mut child) = child else { continue; };
        match pump(&mut child, &action, cancel, end) {
            Ok(Some(value)) => return Ok(value),
            Ok(None) => continue, // A reaped helper rejected this selection target.
            Err(error) => {
                // The leader is still unreaped, so this group ID cannot have
                // been reused. Descendants may still hold the output pipe.
                terminate(&mut child);
                if let AttemptError::Stop(message) = error { return Err(message); }
            }
        }
    }
    Err("Clipboard unavailable")
}

fn terminate(child: &mut Child) {
    unsafe { libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL); }
    let _ = child.wait();
}

fn check_deadline(cancel: &AtomicBool, end: Instant) -> Result<(), &'static str> {
    if cancel.load(Ordering::Acquire) { Err("Clipboard cancelled") }
    else if Instant::now() >= end { Err("Clipboard timed out") }
    else { Ok(()) }
}

fn pump(child: &mut Child, action: &ClipboardAction, cancel: &AtomicBool, end: Instant)
    -> Result<Option<Completion>, AttemptError>
{
    let mut input = child.stdin.take();
    let mut output = child.stdout.take();
    if let Some(pipe) = &input { nonblocking(pipe).map_err(|_| AttemptError::Failed)?; }
    if let Some(pipe) = &output { nonblocking(pipe).map_err(|_| AttemptError::Failed)?; }
    let mut bytes = Vec::new();
    let mut sent = 0;
    let mut chunk = [0; 16 * 1024];
    loop {
        check_deadline(cancel, end).map_err(AttemptError::Stop)?;
        let step = match (action, input.as_mut(), output.as_mut()) {
            (ClipboardAction::Copy(text), Some(writer), _) if sent < text.len() => {
                writer.write(&text.as_bytes()[sent..]).map(|count| { sent += count; count })
            }
            (_, Some(_), _) => { input.take(); continue; }
            (_, _, Some(reader)) => match reader.read(&mut chunk) {
                Ok(0) => { output.take(); continue; }
                Ok(n) if n <= MAX_PENDING_INPUT - bytes.len() => {
                    bytes.extend_from_slice(&chunk[..n]);
                    Ok(n)
                }
                Ok(_) => return Err(AttemptError::Stop("Clipboard exceeds 4 MiB")),
                Err(error) => Err(error),
            },
            _ => {
                let status = match child.try_wait() {
                    Ok(status) => status,
                    // A launcher can inherit SIGCHLD=SIG_IGN. If the child has
                    // already been reaped, its group ID no longer belongs to us.
                    Err(e) if e.raw_os_error() == Some(libc::ECHILD) => return Ok(None),
                    Err(_) => return Err(AttemptError::Failed),
                };
                if let Some(status) = status {
                    if !status.success() { return Ok(None); }
                    return match action {
                        ClipboardAction::Copy(_) => Ok(Some(Completion::Copied)),
                        // Child is already reaped. Invalid text can try the
                        // selection owner's alternative target.
                        ClipboardAction::Paste => Ok(String::from_utf8(bytes).ok().map(Completion::Paste)),
                    };
                }
                Ok(0)
            }
        };
        match step {
            Ok(0) => {}
            Ok(_) => continue,
            Err(ref e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(ref e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(_) => return Err(AttemptError::Failed),
        }
        thread::sleep(Duration::from_millis(4));
    }
}

pub(super) fn prepare_paste(mut text: String, bracketed: bool) -> String {
    if bracketed {
        // A pasted escape or C1 CSI could otherwise terminate the frame.
        text.retain(|ch| ch != '\x1b' && !('\u{80}'..='\u{9f}').contains(&ch));
        text
    } else {
        text.replace("\r\n", "\n").replace('\n', "\r")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_reader(mut command: Command, duration: Duration) -> Result<Option<Completion>, AttemptError> {
        let mut child = command.process_group(0).stdin(Stdio::null())
            .stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let result = pump(&mut child, &ClipboardAction::Paste, &AtomicBool::new(false), Instant::now() + duration);
        if result.is_err() { terminate(&mut child); }
        result
    }

    #[test]
    fn oversized_clipboard_is_rejected_without_a_partial_paste() {
        let mut cmd = Command::new("head");
        cmd.args(["-c", &(MAX_PENDING_INPUT + 1).to_string(), "/dev/zero"]);
        let result = test_reader(cmd, Duration::from_secs(4));
        assert!(matches!(result, Err(AttemptError::Stop("Clipboard exceeds 4 MiB"))));
    }

    #[test]
    fn clipboard_owner_that_holds_a_pipe_open_times_out() {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "sleep 10 & exit 0"]);
        let result = test_reader(cmd, Duration::from_millis(80));
        assert!(matches!(result, Err(AttemptError::Stop("Clipboard timed out"))));
    }

    #[test]
    fn paste_preserves_utf8_and_normalizes_for_the_current_mode() {
        assert_eq!(prepare_paste("A界\r\nB\nC".into(), false), "A界\rB\rC");
        assert_eq!(prepare_paste("界\n\x1b[201~\u{9b}m".into(), true), "界\n[201~m");
    }
}
