//! Coalesced slider writes. Each control has at most one running and one queued operation.
use crate::{model::{Aurora, SettingsData}, panel, outputs, system, AnyResult};
use std::{path::PathBuf, sync::{Arc, Mutex, atomic::{AtomicU64, Ordering}}, thread};

#[derive(Default)]
pub(crate) struct Writes {
    generation: Arc<AtomicU64>,
    busy: bool,
    queued: Option<u8>,
}

impl Writes {
    pub(crate) fn version(&self) -> u64 { self.generation.load(Ordering::SeqCst) }
    pub(crate) fn busy(&self) -> bool { self.busy }
    pub(crate) fn invalidate(&mut self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.queued = None;
    }
    fn queue(&mut self, value: u8) { self.invalidate(); self.queued = Some(value); }
    fn take_next(&mut self) -> Option<(u8, u64, Arc<AtomicU64>)> {
        if self.busy { return None; }
        let value = self.queued.take()?;
        self.busy = true;
        Some((value, self.version(), self.generation.clone()))
    }
}

impl Aurora {
    pub(crate) fn queue_brightness(&mut self, value: u8) {
        if self.screen_asleep || self.sleeping_panel.pending() {
            self.settings.display_status = Some("Waiting for the panel to wake.".into());
            return;
        }
        self.brightness_writes.queue(value);
        self.settings.display_status = Some(format!("Setting brightness to {value}%…"));
        self.start_next_brightness();
    }

    fn start_next_brightness(&mut self) {
        let Some((value, version, generation)) = self.brightness_writes.take_next() else { return };
        let tx = self.settings_data_tx.clone();
        let output = self.output_name.clone();
        let seat = self.panel_seat.clone();
        let expected = self.panel_path();
        let display = self.display.clone();
        let gate = self.panel_gate.clone();
        thread::spawn(move || {
            let result = output.ok_or_else(|| "No display output is selected.".to_owned())
                .and_then(|name| set_brightness(&display, &name, seat, expected, value, gate, || generation.load(Ordering::SeqCst) == version));
            let _ = tx.send(SettingsData::Brightness { version, result });
        });
    }

    pub(crate) fn finish_brightness(&mut self, version: u64, result: Result<u8, String>) -> AnyResult<()> {
        self.brightness_writes.busy = false;
        if self.brightness_writes.version() == version {
            self.settings.display_status = Some(match result {
                Ok(value) => {
                    self.settings.brightness_percent = value;
                    system::save_app_commands(&self.settings)?;
                    format!("Brightness set to {value}%")
                }
                Err(error) => error,
            });
            self.refresh_outputs();
        }
        self.start_next_brightness();
        Ok(())
    }
}

fn set_brightness(
    display: &str, name: &str, seat: Option<panel::PanelSeat>, expected: Option<PathBuf>,
    value: u8, gate: Arc<Mutex<()>>, current: impl Fn() -> bool,
) -> Result<u8, String> {
    let fresh = outputs::query(display)?;
    let output = fresh.iter().find(|o| o.name == name && o.modes.iter().any(|m| m.current))
        .ok_or_else(|| "This output is no longer active.".to_owned())?;
    if !current() { return Err("Brightness selection changed.".into()); }
    if let Some(seat) = seat.filter(|_| panel::internal(name)) {
        let _guard = gate.lock().map_err(|_| "Panel control unavailable")?;
        let path = seat.backlight(&fresh).filter(|p| Some(p) == expected.as_ref())
            .ok_or_else(|| "This session cannot verify ownership of the panel backlight.".to_owned())?;
        if !current() { return Err("Brightness selection changed.".into()); }
        let max = panel::read_level(&path, "max_brightness").filter(|n| *n > 0).ok_or("Could not read the panel range")?;
        let level = panel::level_for_percent(max, value);
        if !panel::write_verified(&path, "brightness", level) {
            // A udev/privileged brightness helper is safe only for the exact, freshly bound device.
            let device = path.file_name().ok_or("Unnamed backlight")?;
            if !current() || seat.backlight(&fresh).as_ref() != Some(&path) { return Err("Panel ownership changed.".into()); }
            let mut cmd = std::process::Command::new("brightnessctl");
            cmd.arg("--device").arg(device).args(["set", &level.to_string()]);
            if !crate::procutil::control_output(&mut cmd).is_some_and(|o| o.status.success())
                || panel::read_level(&path, "brightness") != Some(level) {
                return Err("Could not set the panel backlight.".into());
            }
        }
        return panel::percent_from_level(&path).ok_or_else(|| "Could not verify panel brightness.".into());
    }
    system::apply_xrandr_brightness(display, Some(&output.name), value)?;
    outputs::query(display)?.iter().find(|o| o.name == name).and_then(|o| o.brightness)
        .ok_or_else(|| "Could not verify output brightness.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesces_busy_updates_and_invalidates_obsolete_readbacks() {
        let mut writes = Writes::default();
        writes.queue(30);
        let (_, first, guard) = writes.take_next().unwrap();
        writes.queue(50); writes.queue(80);
        assert!(writes.take_next().is_none());
        assert_ne!(first, guard.load(Ordering::SeqCst));
        writes.busy = false;
        assert_eq!(writes.take_next().unwrap().0, 80);
        writes.queue(70); writes.invalidate();
        writes.busy = false;
        assert!(writes.take_next().is_none());
    }
}
