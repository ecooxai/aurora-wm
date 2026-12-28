//! Run a single bounded clipboard transfer without blocking X events or PTY reads.
use super::term::MAX_PENDING_INPUT;
use super::x11_selection::{self, ReadError};
use std::io;
use std::sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(2);

pub(super) enum ClipboardAction {
    Paste,
    /// Paste the text most recently selected in any program.
    PastePrimary,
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

fn transfer(action: ClipboardAction, cancel: &AtomicBool) -> TransferResult {
    match action {
        ClipboardAction::Copy(text) => {
            if x11_selection::own("CLIPBOARD", x11_selection::text_offer(&text)) {
                Ok(Completion::Copied)
            } else {
                Err("Clipboard unavailable")
            }
        }
        ClipboardAction::Paste | ClipboardAction::PastePrimary => {
            let selection = if matches!(action, ClipboardAction::Paste) { "CLIPBOARD" } else { "PRIMARY" };
            match x11_selection::read_text(selection, MAX_PENDING_INPUT, TIMEOUT, Some(cancel)) {
                Ok(text) => Ok(Completion::Paste(text)),
                Err(error) => Err(read_error_message(error)),
            }
        }
    }
}

fn read_error_message(error: ReadError) -> &'static str {
    match error {
        ReadError::TooLarge => "Clipboard exceeds 4 MiB",
        ReadError::TimedOut => "Clipboard timed out",
        ReadError::Cancelled => "Clipboard cancelled",
        ReadError::Unavailable => "Clipboard is empty",
        ReadError::NoDisplay => "Clipboard unavailable",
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

    #[test]
    fn read_errors_keep_their_notices() {
        assert_eq!(read_error_message(ReadError::TooLarge), "Clipboard exceeds 4 MiB");
        assert_eq!(read_error_message(ReadError::TimedOut), "Clipboard timed out");
    }

    #[test]
    fn paste_preserves_utf8_and_normalizes_for_the_current_mode() {
        assert_eq!(prepare_paste("A界\r\nB\nC".into(), false), "A界\rB\rC");
        assert_eq!(prepare_paste("界\n\x1b[201~\u{9b}m".into(), true), "界\n[201~m");
    }
}
