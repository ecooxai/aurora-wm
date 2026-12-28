//! Native X11 selection transfer for the CLIPBOARD and PRIMARY selections.
//!
//! Reading converts a selection into a property on a private, unmapped window
//! (including ICCCM INCR transfers). Writing claims ownership from a dedicated
//! thread with its own connection that answers SelectionRequest events until
//! another client takes the selection. Neither direction needs xclip or xsel.
#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::Event;
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

/// Text targets offered for owned text, preferred first when reading.
pub const TEXT_TARGETS: &[&str] = &[
    "UTF8_STRING",
    "text/plain;charset=utf-8",
    "text/plain",
    "STRING",
    "TEXT",
];

const POLL_STEP: Duration = Duration::from_millis(3);
const INCR_IDLE_LIMIT: Duration = Duration::from_secs(20);

#[derive(Debug, PartialEq, Eq)]
pub enum ReadError {
    NoDisplay,
    /// No owner, or the owner refused the requested target.
    Unavailable,
    TimedOut,
    Cancelled,
    TooLarge,
}

struct Reader {
    conn: RustConnection,
    window: Window,
    property: Atom,
    incr: Atom,
}

impl Reader {
    fn open() -> Result<Self, ReadError> {
        let (conn, screen_num) = RustConnection::connect(None).map_err(|_| ReadError::NoDisplay)?;
        let root = conn.setup().roots[screen_num].root;
        let window = conn.generate_id().map_err(|_| ReadError::NoDisplay)?;
        conn.create_window(
            0,
            window,
            root,
            -10,
            -10,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            0,
            &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )
        .map_err(|_| ReadError::NoDisplay)?;
        let property = intern(&conn, "AURORA_SELECTION_DATA").ok_or(ReadError::NoDisplay)?;
        let incr = intern(&conn, "INCR").ok_or(ReadError::NoDisplay)?;
        Ok(Self { conn, window, property, incr })
    }

    fn wait(
        &self,
        end: Instant,
        cancel: Option<&AtomicBool>,
        mut accept: impl FnMut(&Event) -> bool,
    ) -> Result<Event, ReadError> {
        let _ = self.conn.flush();
        loop {
            if cancel.is_some_and(|flag| flag.load(Ordering::Acquire)) {
                return Err(ReadError::Cancelled);
            }
            match self.conn.poll_for_event() {
                Ok(Some(event)) => {
                    if accept(&event) {
                        return Ok(event);
                    }
                    continue;
                }
                Ok(None) => {}
                Err(_) => return Err(ReadError::NoDisplay),
            }
            if Instant::now() >= end {
                return Err(ReadError::TimedOut);
            }
            thread::sleep(POLL_STEP);
        }
    }

    fn take_property(&self, limit: usize) -> Result<(Atom, Vec<u8>), ReadError> {
        let long_length = u32::try_from(limit / 4 + 1).unwrap_or(u32::MAX);
        let reply = self
            .conn
            .get_property(true, self.window, self.property, AtomEnum::ANY, 0, long_length)
            .map_err(|_| ReadError::NoDisplay)?
            .reply()
            .map_err(|_| ReadError::Unavailable)?;
        if reply.bytes_after > 0 || reply.value.len() > limit {
            // Ensure the oversized property is not left behind on our window.
            let _ = self.conn.delete_property(self.window, self.property);
            return Err(ReadError::TooLarge);
        }
        Ok((reply.type_, reply.value))
    }

    fn convert(
        &self,
        selection: Atom,
        target: Atom,
        limit: usize,
        end: Instant,
        cancel: Option<&AtomicBool>,
    ) -> Result<(Atom, Vec<u8>), ReadError> {
        self.conn
            .convert_selection(self.window, selection, target, self.property, x11rb::CURRENT_TIME)
            .map_err(|_| ReadError::NoDisplay)?;
        let window = self.window;
        let event = self.wait(end, cancel, |event| {
            matches!(event, Event::SelectionNotify(ev) if ev.requestor == window && ev.selection == selection)
        })?;
        let Event::SelectionNotify(notify) = event else { unreachable!() };
        if notify.property == x11rb::NONE {
            return Err(ReadError::Unavailable);
        }
        let (kind, value) = self.take_property(limit)?;
        if kind != self.incr {
            return Ok((kind, value));
        }
        // INCR: the owner writes successive chunks, each after we delete the
        // previous one, and finishes with a zero-length property.
        let mut data = Vec::new();
        let mut chunk_type = x11rb::NONE;
        let property = self.property;
        loop {
            let chunk_end = end.max(Instant::now() + Duration::from_secs(2));
            self.wait(chunk_end, cancel, |event| {
                matches!(event, Event::PropertyNotify(ev)
                    if ev.window == window && ev.atom == property && ev.state == Property::NEW_VALUE)
            })?;
            let (kind, value) = self.take_property(limit.saturating_sub(data.len()))?;
            if value.is_empty() {
                return Ok((chunk_type, data));
            }
            chunk_type = kind;
            data.extend_from_slice(&value);
            if data.len() > limit {
                return Err(ReadError::TooLarge);
            }
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        let _ = self.conn.destroy_window(self.window);
        let _ = self.conn.flush();
    }
}

fn intern(conn: &RustConnection, name: &str) -> Option<Atom> {
    conn.intern_atom(false, name.as_bytes()).ok()?.reply().ok().map(|r| r.atom)
}

fn atom_name(conn: &RustConnection, atom: Atom) -> Option<String> {
    let reply = conn.get_atom_name(atom).ok()?.reply().ok()?;
    String::from_utf8(reply.name).ok()
}

/// Reads one target of a selection as raw bytes.
pub fn read(
    selection: &str,
    target: &str,
    limit: usize,
    timeout: Duration,
    cancel: Option<&AtomicBool>,
) -> Result<Vec<u8>, ReadError> {
    let end = Instant::now() + timeout;
    let reader = Reader::open()?;
    let selection = intern(&reader.conn, selection).ok_or(ReadError::NoDisplay)?;
    let target = intern(&reader.conn, target).ok_or(ReadError::NoDisplay)?;
    if owner(&reader.conn, selection) == x11rb::NONE {
        return Err(ReadError::Unavailable);
    }
    reader.convert(selection, target, limit, end, cancel).map(|(_, data)| data)
}

fn owner(conn: &RustConnection, selection: Atom) -> Window {
    conn.get_selection_owner(selection)
        .ok()
        .and_then(|cookie| cookie.reply().ok())
        .map_or(x11rb::NONE, |reply| reply.owner)
}

/// Lists the targets the current owner of `selection` offers.
pub fn targets(selection: &str, timeout: Duration) -> Result<Vec<String>, ReadError> {
    let end = Instant::now() + timeout;
    let reader = Reader::open()?;
    let selection = intern(&reader.conn, selection).ok_or(ReadError::NoDisplay)?;
    let targets = intern(&reader.conn, "TARGETS").ok_or(ReadError::NoDisplay)?;
    if owner(&reader.conn, selection) == x11rb::NONE {
        return Err(ReadError::Unavailable);
    }
    let (_, data) = reader.convert(selection, targets, 64 * 1024, end, None)?;
    Ok(data
        .chunks_exact(4)
        .map(|b| u32::from_ne_bytes([b[0], b[1], b[2], b[3]]))
        .filter_map(|atom| atom_name(&reader.conn, atom))
        .collect())
}

/// Reads a selection as text, trying UTF-8 targets before Latin-1 STRING.
pub fn read_text(
    selection: &str,
    limit: usize,
    timeout: Duration,
    cancel: Option<&AtomicBool>,
) -> Result<String, ReadError> {
    let end = Instant::now() + timeout;
    let reader = Reader::open()?;
    let selection_atom = intern(&reader.conn, selection).ok_or(ReadError::NoDisplay)?;
    if owner(&reader.conn, selection_atom) == x11rb::NONE {
        return Err(ReadError::Unavailable);
    }
    let string = intern(&reader.conn, "STRING").ok_or(ReadError::NoDisplay)?;
    let mut last = ReadError::Unavailable;
    for name in ["UTF8_STRING", "text/plain;charset=utf-8", "STRING", "TEXT"] {
        let target = intern(&reader.conn, name).ok_or(ReadError::NoDisplay)?;
        match reader.convert(selection_atom, target, limit, end, cancel) {
            Ok((kind, data)) => {
                if let Ok(text) = String::from_utf8(data.clone()) {
                    return Ok(text);
                }
                if kind == string || name == "STRING" {
                    return Ok(data.iter().map(|&b| b as char).collect());
                }
                last = ReadError::Unavailable;
            }
            Err(error @ (ReadError::TimedOut | ReadError::Cancelled | ReadError::NoDisplay | ReadError::TooLarge)) => {
                return Err(error);
            }
            Err(error) => last = error,
        }
    }
    Err(last)
}

/// Content offered by an owned selection: each target name maps to bytes.
pub type Offer = Vec<(String, Arc<[u8]>)>;

pub fn text_offer(text: &str) -> Offer {
    let bytes: Arc<[u8]> = Arc::from(text.as_bytes());
    TEXT_TARGETS.iter().map(|name| (name.to_string(), Arc::clone(&bytes))).collect()
}

/// Takes ownership of `selection` and serves `offer` from a background thread
/// until another client becomes the owner. Returns once ownership is confirmed.
pub fn own(selection: &str, offer: Offer) -> bool {
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let selection = selection.to_string();
    let spawned = thread::Builder::new()
        .name("aurora-selection-owner".into())
        .spawn(move || serve(&selection, offer, ready_tx));
    if spawned.is_err() {
        return false;
    }
    ready_rx.recv_timeout(Duration::from_secs(2)).unwrap_or(false)
}

struct Incr {
    data: Arc<[u8]>,
    sent: usize,
    kind: Atom,
    last: Instant,
}

fn serve(selection: &str, offer: Offer, ready: mpsc::SyncSender<bool>) {
    let Ok((conn, screen_num)) = RustConnection::connect(None) else {
        let _ = ready.send(false);
        return;
    };
    let root = conn.setup().roots[screen_num].root;
    let Some(window) = conn.generate_id().ok() else {
        let _ = ready.send(false);
        return;
    };
    let names = ["TARGETS", "TIMESTAMP", "MULTIPLE", "INCR", "AURORA_SELECTION_STAMP", selection];
    let atoms: Option<Vec<Atom>> = names.iter().map(|name| intern(&conn, name)).collect();
    let offered: Option<Vec<(Atom, Arc<[u8]>)>> = offer
        .iter()
        .map(|(name, data)| intern(&conn, name).map(|atom| (atom, Arc::clone(data))))
        .collect();
    let (Some(atoms), Some(offered)) = (atoms, offered) else {
        let _ = ready.send(false);
        return;
    };
    let [targets_atom, timestamp_atom, _multiple, incr_atom, stamp_atom, selection_atom] = atoms[..] else {
        unreachable!()
    };
    let created = conn
        .create_window(
            0, window, root, -10, -10, 1, 1, 0,
            WindowClass::INPUT_ONLY, 0,
            &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )
        .is_ok();
    // A real server timestamp (ICCCM 2.1) comes from a zero-length append.
    let stamped = created
        && conn
            .change_property8(PropMode::APPEND, window, stamp_atom, AtomEnum::STRING, &[])
            .is_ok()
        && conn.flush().is_ok();
    let mut time = x11rb::CURRENT_TIME;
    if stamped {
        let end = Instant::now() + Duration::from_secs(1);
        while Instant::now() < end {
            match conn.poll_for_event() {
                Ok(Some(Event::PropertyNotify(ev))) if ev.window == window => {
                    time = ev.time;
                    break;
                }
                Ok(Some(_)) => {}
                Ok(None) => thread::sleep(POLL_STEP),
                Err(_) => break,
            }
        }
    }
    let owned = stamped
        && conn.set_selection_owner(window, selection_atom, time).is_ok()
        && owner(&conn, selection_atom) == window;
    let _ = ready.send(owned);
    if !owned {
        return;
    }
    // Leave headroom for the request header in each chunk.
    let chunk = (conn.maximum_request_bytes().saturating_sub(64)).clamp(4096, 256 * 1024);
    let mut transfers: HashMap<(Window, Atom), Incr> = HashMap::new();
    loop {
        let Ok(event) = conn.wait_for_event() else { return };
        match event {
            Event::SelectionClear(ev) if ev.selection == selection_atom => {
                if transfers.is_empty() {
                    return;
                }
                // Finish INCR transfers already in progress, then exit.
            }
            Event::SelectionRequest(ev) if ev.selection == selection_atom && ev.owner == window => {
                let property = if ev.property == x11rb::NONE { ev.target } else { ev.property };
                let mut answered = x11rb::NONE;
                if ev.target == targets_atom {
                    let mut list = vec![targets_atom, timestamp_atom];
                    list.extend(offered.iter().map(|(atom, _)| *atom));
                    if conn.change_property32(PropMode::REPLACE, ev.requestor, property, AtomEnum::ATOM, &list).is_ok() {
                        answered = property;
                    }
                } else if ev.target == timestamp_atom {
                    if conn.change_property32(PropMode::REPLACE, ev.requestor, property, AtomEnum::INTEGER, &[time]).is_ok() {
                        answered = property;
                    }
                } else if let Some((kind, data)) = offered.iter().find(|(atom, _)| *atom == ev.target) {
                    if data.len() <= chunk {
                        if conn.change_property8(PropMode::REPLACE, ev.requestor, property, *kind, data).is_ok() {
                            answered = property;
                        }
                    } else {
                        let attrs = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
                        let size = u32::try_from(data.len()).unwrap_or(u32::MAX);
                        if conn.change_window_attributes(ev.requestor, &attrs).is_ok()
                            && conn.change_property32(PropMode::REPLACE, ev.requestor, property, incr_atom, &[size]).is_ok()
                        {
                            transfers.insert(
                                (ev.requestor, property),
                                Incr { data: Arc::clone(data), sent: 0, kind: *kind, last: Instant::now() },
                            );
                            answered = property;
                        }
                    }
                }
                let notify = SelectionNotifyEvent {
                    response_type: SELECTION_NOTIFY_EVENT,
                    sequence: 0,
                    time: ev.time,
                    requestor: ev.requestor,
                    selection: ev.selection,
                    target: ev.target,
                    property: answered,
                };
                let _ = conn.send_event(false, ev.requestor, EventMask::NO_EVENT, notify);
                let _ = conn.flush();
            }
            Event::PropertyNotify(ev) if ev.state == Property::DELETE => {
                let key = (ev.window, ev.atom);
                if let Some(transfer) = transfers.get_mut(&key) {
                    let end = (transfer.sent + chunk).min(transfer.data.len());
                    let piece = &transfer.data[transfer.sent..end];
                    let finished = piece.is_empty();
                    let _ = conn.change_property8(PropMode::REPLACE, ev.window, ev.atom, transfer.kind, piece);
                    transfer.sent = end;
                    transfer.last = Instant::now();
                    if finished {
                        transfers.remove(&key);
                        let _ = conn.change_window_attributes(
                            ev.window,
                            &ChangeWindowAttributesAux::new().event_mask(EventMask::NO_EVENT),
                        );
                    }
                    let _ = conn.flush();
                }
            }
            _ => {}
        }
        transfers.retain(|_, transfer| transfer.last.elapsed() < INCR_IDLE_LIMIT);
        let lost = owner(&conn, selection_atom) != window;
        if lost && transfers.is_empty() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display_available() -> bool {
        RustConnection::connect(None).is_ok()
    }

    #[test]
    fn owned_text_round_trips_including_incr() {
        if !display_available() {
            eprintln!("skipped: no X display");
            return;
        }
        // A private selection name keeps this test away from the user's clipboard.
        let selection = format!("AURORA_TEST_SELECTION_{}", std::process::id());
        let text = "Aurora 界 clipboard ✓";
        assert!(own(&selection, text_offer(text)));
        let timeout = Duration::from_secs(3);
        assert_eq!(read_text(&selection, 1024, timeout, None).unwrap(), text);
        let names = targets(&selection, timeout).unwrap();
        assert!(names.iter().any(|n| n == "UTF8_STRING"));
        assert!(names.iter().any(|n| n == "TARGETS"));
        assert_eq!(read_text(&selection, 4, timeout, None), Err(ReadError::TooLarge));

        // Larger than one request: forces INCR chunks.
        let big: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
        let offer = vec![("application/x-aurora-test".to_string(), Arc::<[u8]>::from(big.clone()))];
        assert!(own(&selection, offer));
        let got = read(&selection, "application/x-aurora-test", 8 << 20, Duration::from_secs(10), None).unwrap();
        assert_eq!(got.len(), big.len());
        assert!(got == big);
        assert_eq!(
            read(&selection, "image/png", 1024, timeout, None),
            Err(ReadError::Unavailable)
        );
    }
}
