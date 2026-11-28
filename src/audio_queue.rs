//! One audio writer per WM. Coalesce repeated changes of the same control and
//! carry the actual requested endpoint through the entire operation.
use crate::{model::{Aurora, AudioDevice, AudioDeviceKind, AudioTarget, SettingsData, SettingsTab}, system};
use std::{collections::VecDeque, sync::{Arc, atomic::{AtomicU64, Ordering}}, thread};

#[derive(Clone)]
enum Change {
    Volume { target: AudioTarget, percent: u8 },
    Device { kind: AudioDeviceKind, device: AudioDevice },
}

impl Change {
    fn slot(&self) -> usize {
        match self {
            Self::Volume { .. } => 0,
            Self::Device { kind: AudioDeviceKind::Output, .. } => 1,
            Self::Device { kind: AudioDeviceKind::Input, .. } => 2,
        }
    }
    fn apply(self, current: impl Fn() -> bool) -> Result<String, String> {
        match self {
            Self::Volume { target, percent } => {
                system::set_audio_volume_percent(&target, percent, &current)?;
                Ok(format!("Volume set to {percent}%"))
            }
            Self::Device { kind, device } => {
                system::set_default_audio_device(kind, &device, &current)?;
                let label = if kind == AudioDeviceKind::Output { "Output" } else { "Input" };
                Ok(format!("{label} set to {}", device.label))
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct AudioQueue {
    epoch: u64,
    versions: [Arc<AtomicU64>; 3],
    active: bool,
    pending: VecDeque<Change>,
    intended_output: Option<AudioTarget>,
}

impl AudioQueue {
    pub(crate) fn busy(&self) -> bool { self.active || !self.pending.is_empty() }
    pub(crate) fn version(&self) -> u64 { self.epoch }
    pub(crate) fn accepts_read(&self, epoch: u64) -> bool { self.epoch == epoch && !self.busy() }
    pub(crate) fn accept_target(&mut self) { self.intended_output = None; }

    fn invalidate(&mut self, slot: usize) {
        self.versions[slot].fetch_add(1, Ordering::SeqCst);
        self.pending.retain(|change| change.slot() != slot);
    }

    fn push(&mut self, change: Change) {
        if let Change::Device { kind: AudioDeviceKind::Output, device } = &change {
            self.intended_output = Some(device.target());
            self.invalidate(0);
        }
        self.epoch += 1;
        self.invalidate(change.slot());
        self.pending.push_back(change);
    }

    fn dispatch<T: Send + 'static>(&mut self, sender: std::sync::mpsc::Sender<T>,
        work: impl FnOnce(Change, u64, Arc<AtomicU64>, u64) -> T + Send + 'static) {
        if self.active { return; }
        let Some(change) = self.pending.pop_front() else { return };
        self.active = true;
        let generation = self.versions[change.slot()].clone();
        let version = generation.load(Ordering::SeqCst);
        let epoch = self.epoch;
        thread::spawn(move || { let _ = sender.send(work(change, epoch, generation, version)); });
    }
}

impl Aurora {
    pub(crate) fn queue_volume(&mut self, percent: u8) {
        let target = self.audio_queue.intended_output.clone().or_else(|| self.settings_cache.audio_target.clone());
        if let Some(target) = target {
            self.audio_queue.push(Change::Volume { target, percent });
            self.settings.audio_status = Some(format!("Setting volume to {percent}%…"));
            self.start_audio_job();
        } else {
            self.settings.audio_status = Some("Waiting for the current audio output.".into());
            self.request_settings_data(SettingsTab::Audio);
        }
    }

    pub(crate) fn queue_audio_device(&mut self, kind: AudioDeviceKind, device: &AudioDevice) {
        self.settings.audio_status = Some(format!("Switching to {}…", device.label));
        self.audio_queue.push(Change::Device { kind, device: device.clone() });
        self.start_audio_job();
    }

    fn start_audio_job(&mut self) {
        self.audio_queue.dispatch(self.settings_data_tx.clone(), |change, version, generation, slot_version| {
            let status = change.apply(|| generation.load(Ordering::SeqCst) == slot_version);
            SettingsData::AudioApplied { version, status }
        });
    }

    pub(crate) fn finish_audio_job(&mut self, version: u64, status: Result<String, String>) {
        self.audio_queue.active = false;
        if self.audio_queue.epoch == version {
            self.settings.audio_status = Some(status.unwrap_or_else(|err| err));
        }
        self.start_audio_job();
        // Also refresh on cancellation and failure. A concurrent older read
        // will arrange its replacement when it notices the epoch mismatch.
        if !self.audio_queue.busy() { self.request_settings_data(SettingsTab::Audio); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AudioBackend;
    use std::{sync::mpsc, time::Duration};

    #[test]
    fn stalled_device_worker_leaves_dispatch_free_and_rejects_stale_readbacks() {
        let mut queue = AudioQueue::default();
        let device = AudioDevice { backend: AudioBackend::Pulse, id: "1".into(), name: "B".into(), label: "B".into(), is_default: false };
        queue.push(Change::Device { kind: AudioDeviceKind::Output, device });
        let first_epoch = queue.version();
        let (started, awaiting) = mpsc::channel();
        let (sent, done) = mpsc::channel();
        queue.dispatch(sent, move |_, epoch, _, _| {
            started.send(()).unwrap();
            let mut stalled = std::process::Command::new("sleep");
            stalled.arg("5");
            let failure = crate::procutil::bounded_output(&mut stalled, "device fixture", Duration::from_millis(180)).unwrap_err();
            assert!(failure.contains("timed out"));
            epoch
        });
        awaiting.recv_timeout(Duration::from_secs(1)).unwrap();
        // Model the next UI events while the worker is still awaiting a helper.
        queue.push(Change::Volume { target: AudioTarget::Pulse("B".into()), percent: 45 });
        queue.push(Change::Volume { target: AudioTarget::Pulse("B".into()), percent: 70 });
        assert_eq!(queue.pending.len(), 1);
        assert!(!queue.accepts_read(first_epoch));
        assert!(done.try_recv().is_err());
        assert_eq!(done.recv_timeout(Duration::from_secs(1)).unwrap(), first_epoch);
        queue.active = false;
        let (next, got) = mpsc::channel();
        queue.dispatch(next, |change, _, _, _| match change { Change::Volume { percent, .. } => percent, _ => 0 });
        assert_eq!(got.recv_timeout(Duration::from_secs(1)).unwrap(), 70);
        queue.active = false;
        assert!(!queue.accepts_read(first_epoch));
        assert!(queue.accepts_read(queue.version()));
    }
}
