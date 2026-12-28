//! Session pointer speeds and persistent touchpad tapping over native XInput.
//! The XLibre libinput factor covers wheel and continuous scrolling. Upstream
//! libinput's pixel-distance fallback covers continuous scrolling only.
use crate::AnyResult;
use crate::SIDEBAR_WIDTH;
use crate::canvas::{BLUE, Canvas, Color, INK, MINT_DARK, MUTED};
use crate::model::{Aurora, SettingsTab};
use crate::wm_extras::{SHORTCUT_ACTIONS, format_shortcut, shortcut_by_index};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xinput::{
    self, ConnectionExt as _, DeviceClassData, DeviceType, ValuatorMode, XIChangePropertyAux,
    XIGetPropertyItems,
};
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt as _, PropMode, Window};

pub(crate) const CONTENT_TOP: i32 = 82;
pub(crate) const TAP_ROW_Y: i32 = 349;
const TAP_ROW_HEIGHT: i32 = 54;
pub(crate) const SHORTCUT_TOP: i32 = 438;
pub(crate) const SHORTCUT_STRIDE: i32 = 46;
pub(crate) const CONTENT_BOTTOM: i32 = 664;
const POINTER_Y: i32 = 138;
const SCROLL_Y: i32 = 232;
const MIN_SCROLL: u16 = 25;
const MAX_SCROLL: u16 = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Control {
    Pointer,
    Scroll,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Speeds {
    /// Native libinput normalized acceleration, in hundredths (-100..100).
    pub(crate) pointer: i16,
    /// Scroll amount relative to the driver's baseline, in percent.
    pub(crate) scroll: u16,
}
impl Default for Speeds {
    fn default() -> Self {
        Self {
            pointer: 25,
            scroll: 60,
        }
    }
}
impl Speeds {
    fn fraction(self, control: Control) -> f32 {
        match control {
            Control::Pointer => f32::from(self.pointer + 100) / 200.0,
            // Logarithmic makes slow speeds as easy to choose as fast ones.
            Control::Scroll => {
                (f32::from(self.scroll) / f32::from(MIN_SCROLL)).ln()
                    / (f32::from(MAX_SCROLL) / f32::from(MIN_SCROLL)).ln()
            }
        }
        .clamp(0.0, 1.0)
    }
    fn set_fraction(&mut self, control: Control, fraction: f32) {
        let f = fraction.clamp(0.0, 1.0);
        match control {
            Control::Pointer => self.pointer = (f * 200.0 - 100.0).round() as i16,
            Control::Scroll => {
                self.scroll = (f32::from(MIN_SCROLL)
                    * (f32::from(MAX_SCROLL) / f32::from(MIN_SCROLL)).powf(f))
                .round() as u16
            }
        }
    }
}

pub(crate) struct InputState {
    pub(crate) speeds: Speeds,
    pub(crate) tap_to_click: bool,
    pub(crate) tap_status: String,
    pub(crate) dragging: Option<Control>,
    pub(crate) pointer_status: String,
    pub(crate) scroll_status: String,
}
impl Default for InputState {
    fn default() -> Self {
        Self {
            speeds: Speeds::default(),
            tap_to_click: true,
            tap_status: "Checking touchpad support…".into(),
            dragging: None,
            pointer_status: "Checking pointer devices…".into(),
            scroll_status: "Checking scroll support…".into(),
        }
    }
}

#[derive(Clone, Copy)]
struct Atoms {
    float: Atom,
    accel: Atom,
    factor: Atom,
    distance: Atom,
    distance_default: Atom,
    methods: Atom,
    profile: Atom,
    tapping: Atom,
}
impl Atoms {
    fn new<C: Connection>(conn: &C) -> AnyResult<Self> {
        let atom = |s: &[u8]| -> AnyResult<Atom> { Ok(conn.intern_atom(false, s)?.reply()?.atom) };
        Ok(Self {
            float: atom(b"FLOAT")?,
            accel: atom(b"libinput Accel Speed")?,
            factor: atom(b"libinput Scrolling Factor")?,
            distance: atom(b"libinput Scrolling Pixel Distance")?,
            distance_default: atom(b"libinput Scrolling Pixel Distance Default")?,
            methods: atom(b"libinput Scroll Method Enabled")?,
            profile: atom(b"libinput Accel Profile Enabled")?,
            tapping: atom(b"libinput Tapping Enabled")?,
        })
    }
}

#[derive(Clone, Copy)]
enum ScrollSupport {
    Factor,
    Continuous(i32),
    Unsupported,
}
struct Device {
    id: u16,
    pointer: bool,
    custom_profile: bool,
    scroll: ScrollSupport,
    baseline_distance: Option<i32>,
}

#[derive(Default)]
pub(crate) struct Controller {
    atoms: Option<Atoms>,
    devices: Vec<Device>,
    touchpads: Vec<u16>,
    pending: Option<Instant>,
    refresh: bool,
}

fn property<C: Connection>(
    conn: &C,
    device: u16,
    atom: Atom,
) -> Option<xinput::XIGetPropertyReply> {
    conn.xinput_xi_get_property(device, false, atom, AtomEnum::ANY.into(), 0, 8)
        .ok()?
        .reply()
        .ok()
        .filter(|p| p.bytes_after == 0)
}
fn scalar32<C: Connection>(conn: &C, device: u16, atom: Atom, type_: Atom) -> Option<u32> {
    let p = property(conn, device, atom)?;
    if p.type_ != type_ || p.num_items != 1 {
        return None;
    }
    match p.items {
        XIGetPropertyItems::Data32(v) if v.len() == 1 => Some(v[0]),
        _ => None,
    }
}
fn bytes<C: Connection>(conn: &C, device: u16, atom: Atom) -> Option<Vec<u8>> {
    let p = property(conn, device, atom)?;
    if p.type_ != AtomEnum::INTEGER.into() {
        return None;
    }
    match p.items {
        XIGetPropertyItems::Data8(v) => Some(v),
        _ => None,
    }
}
fn tapping_value<C: Connection>(conn: &C, device: u16, atom: Atom) -> Option<bool> {
    let data = bytes(conn, device, atom)?;
    match data.as_slice() {
        [0] => Some(false),
        [1] => Some(true),
        _ => None,
    }
}

fn set_tapping<C: Connection>(conn: &C, device: u16, atom: Atom, enabled: bool) -> AnyResult<()> {
    let current = tapping_value(conn, device, atom).ok_or("Touchpad tapping unavailable")?;
    if current != enabled {
        conn.xinput_xi_change_property(
            device,
            PropMode::REPLACE,
            atom,
            AtomEnum::INTEGER.into(),
            1,
            &XIChangePropertyAux::Data8(vec![u8::from(enabled)]),
        )?
        .check()?;
        if tapping_value(conn, device, atom) != Some(enabled) {
            return Err("Touchpad did not accept the tapping setting".into());
        }
    }
    Ok(())
}

fn write32<C: Connection>(
    conn: &C,
    device: u16,
    atom: Atom,
    type_: Atom,
    value: u32,
) -> AnyResult<()> {
    conn.xinput_xi_change_property(
        device,
        PropMode::REPLACE,
        atom,
        type_,
        1,
        &XIChangePropertyAux::Data32(vec![value]),
    )?
    .check()?;
    if scalar32(conn, device, atom, type_) != Some(value) {
        return Err("Input driver did not accept the requested value".into());
    }
    Ok(())
}
fn relative_pointer(device: &xinput::XIDeviceInfo) -> bool {
    device.enabled
        && device.type_ == DeviceType::SLAVE_POINTER
        && [0, 1].into_iter().all(|axis| {
            device.classes.iter().any(|class| {
                matches!(&class.data,
            DeviceClassData::Valuator(v) if v.number == axis && v.mode == ValuatorMode::RELATIVE)
            })
        })
}
fn fallback_distance(baseline: i32, percent: u16) -> i32 {
    (baseline as f32 * 100.0 / f32::from(percent.clamp(MIN_SCROLL, MAX_SCROLL)))
        .round()
        .clamp(10.0, 50.0) as i32
}
impl Controller {
    fn init<C: Connection>(&mut self, conn: &C, root: Window) -> AnyResult<()> {
        // 2.2, for the touch events of the keyboard: a later call cannot raise it
        conn.xinput_xi_query_version(2, 2)?.reply()?;
        self.atoms = Some(Atoms::new(conn)?);
        conn.xinput_xi_select_events(
            root,
            &[xinput::EventMask {
                deviceid: 0,
                mask: vec![xinput::XIEventMask::HIERARCHY | xinput::XIEventMask::DEVICE_CHANGED],
            }],
        )?
        .check()?;
        self.discover(conn)
    }
    fn discover<C: Connection>(&mut self, conn: &C) -> AnyResult<()> {
        let Some(a) = self.atoms else {
            return Ok(());
        };
        let devices = conn.xinput_xi_query_device(0u16)?.reply()?.infos;
        self.devices.clear();
        self.touchpads.clear();
        for d in devices {
            if !d.enabled || d.type_ != DeviceType::SLAVE_POINTER {
                continue;
            }
            // Tapping is a driver capability. Touchpads can expose absolute
            // valuators even though taps generate ordinary pointer clicks.
            if tapping_value(conn, d.deviceid, a.tapping).is_some() {
                self.touchpads.push(d.deviceid);
            }
            if !relative_pointer(&d) {
                continue;
            }
            let accel = scalar32(conn, d.deviceid, a.accel, a.float)
                .is_some_and(|v| f32::from_bits(v).is_finite());
            let custom_profile =
                bytes(conn, d.deviceid, a.profile).is_some_and(|v| v.get(2) == Some(&1));
            let baseline = scalar32(
                conn,
                d.deviceid,
                a.distance_default,
                AtomEnum::INTEGER.into(),
            )
            .map(|v| v as i32)
            .filter(|v| (10..=50).contains(v));
            let distance =
                scalar32(conn, d.deviceid, a.distance, AtomEnum::INTEGER.into()).is_some();
            let factor = scalar32(conn, d.deviceid, a.factor, a.float)
                .is_some_and(|v| f32::from_bits(v).is_finite());
            let continuous =
                bytes(conn, d.deviceid, a.methods).is_some_and(|v| v.iter().any(|v| *v != 0));
            let scroll = if factor {
                ScrollSupport::Factor
            } else if distance && continuous && baseline.is_some() {
                ScrollSupport::Continuous(baseline.unwrap())
            } else {
                ScrollSupport::Unsupported
            };
            if accel || !matches!(scroll, ScrollSupport::Unsupported) {
                self.devices.push(Device {
                    id: d.deviceid,
                    pointer: accel && !custom_profile,
                    custom_profile,
                    scroll,
                    baseline_distance: baseline.filter(|_| distance),
                });
            }
        }
        Ok(())
    }
    fn apply_tapping<C: Connection>(&self, conn: &C, state: &mut InputState) {
        let Some(a) = self.atoms else {
            state.tap_status = "Touchpad control unavailable on this display".into();
            return;
        };
        let mut failures = 0;
        for &id in &self.touchpads {
            if let Err(error) = set_tapping(conn, id, a.tapping, state.tap_to_click) {
                failures += 1;
                eprintln!("aurora-wm: touchpad {id} tapping: {error}");
            }
        }
        state.tap_status = if self.touchpads.is_empty() {
            "No compatible touchpad connected".into()
        } else if failures > 0 {
            format!(
                "{} of {} touchpads accepted the setting",
                self.touchpads.len() - failures,
                self.touchpads.len()
            )
        } else if state.tap_to_click {
            "Tap with one finger to click".into()
        } else {
            "Use the physical touchpad button to click".into()
        };
    }

    fn apply<C: Connection>(&self, conn: &C, state: &mut InputState) {
        let Some(a) = self.atoms else {
            return;
        };
        let (mut pointers, mut factor, mut continuous, mut failures, mut custom, mut wheel_missing) =
            (0, 0, 0, 0, 0, 0);
        let mut effective = Vec::new();
        for d in &self.devices {
            if d.pointer {
                match write32(
                    conn,
                    d.id,
                    a.accel,
                    a.float,
                    (f32::from(state.speeds.pointer) / 100.0).to_bits(),
                ) {
                    Ok(()) => pointers += 1,
                    Err(_) => failures += 1,
                }
            } else if d.custom_profile {
                custom += 1;
            }
            let applied = match d.scroll {
                ScrollSupport::Factor => {
                    // A prior Xorg session may have changed distance. Reset to
                    // the device's own baseline so factor is applied exactly once.
                    let reset = d.baseline_distance.map_or(Ok(()), |v| {
                        write32(conn, d.id, a.distance, AtomEnum::INTEGER.into(), v as u32)
                    });
                    reset
                        .and_then(|_| {
                            write32(
                                conn,
                                d.id,
                                a.factor,
                                a.float,
                                (f32::from(state.speeds.scroll) / 100.0).to_bits(),
                            )
                        })
                        .map(|_| factor += 1)
                }
                ScrollSupport::Continuous(base) => {
                    let distance = fallback_distance(base, state.speeds.scroll);
                    write32(
                        conn,
                        d.id,
                        a.distance,
                        AtomEnum::INTEGER.into(),
                        distance as u32,
                    )
                    .map(|_| {
                        continuous += 1;
                        effective.push(format!("{:.2}×", base as f32 / distance as f32));
                    })
                }
                ScrollSupport::Unsupported => {
                    wheel_missing += 1;
                    Ok(())
                }
            };
            if applied.is_err() {
                failures += 1;
            }
        }
        state.pointer_status = if pointers > 0 {
            format!(
                "Applied to {pointers} pointer{}",
                if pointers == 1 { "" } else { "s" }
            )
        } else if custom > 0 {
            "Custom acceleration profile: speed unavailable".into()
        } else {
            "No compatible relative pointer connected".into()
        };
        state.scroll_status = if factor > 0 && continuous == 0 && wheel_missing == 0 {
            format!(
                "Wheel and touchpad · {factor} device{}",
                if factor == 1 { "" } else { "s" }
            )
        } else if factor > 0 {
            format!("{factor} full-support device(s); others have limited scrolling")
        } else if continuous > 0 {
            effective.sort();
            effective.dedup();
            format!(
                "Touchpad only: {} · wheel needs XLibre driver",
                effective.join(" / ")
            )
        } else {
            "Scroll adjustment requires a supported input driver".into()
        };
        if failures > 0 {
            state.scroll_status =
                format!("{failures} driver setting(s) rejected; reconnect or retry");
        }
    }
    pub(crate) fn schedule_refresh(&mut self) {
        self.refresh = true;
        self.pending = Some(Instant::now() + Duration::from_millis(100));
    }
    fn schedule_apply(&mut self) {
        // Throttle instead of postponing forever during continuous motion.
        if self.pending.is_none() {
            self.pending = Some(Instant::now() + Duration::from_millis(40));
        }
    }
}

impl Aurora {
    pub(crate) fn init_pointer_settings(&mut self) {
        match self.input_controller.init(&*self.conn, self.root) {
            Ok(()) => {
                self.input_controller
                    .apply(&*self.conn, &mut self.settings.input);
                self.input_controller
                    .apply_tapping(&*self.conn, &mut self.settings.input);
            }
            Err(e) => {
                self.settings.input.pointer_status =
                    "XInput controls unavailable on this display".into();
                self.settings.input.scroll_status =
                    "Connect a supported pointer to adjust scrolling".into();
                self.settings.input.tap_status =
                    "Touchpad control unavailable on this display".into();
                eprintln!("aurora-wm: input settings unavailable: {e}");
            }
        }
    }
    pub(crate) fn poll_pointer_settings(&mut self) -> AnyResult<bool> {
        if !self
            .input_controller
            .pending
            .is_some_and(|t| Instant::now() >= t)
        {
            return Ok(false);
        }
        self.input_controller.pending = None;
        if self.input_controller.refresh {
            self.input_controller.refresh = false;
            if let Err(e) = self.input_controller.discover(&*self.conn) {
                eprintln!("aurora-wm: input device refresh failed: {e}");
                self.settings.input.scroll_status =
                    "Input device changed; adjustment temporarily unavailable".into();
                self.settings.input.tap_status =
                    "Touchpad detection temporarily unavailable".into();
                return Ok(false);
            }
            self.input_controller
                .apply_tapping(&*self.conn, &mut self.settings.input);
        }
        self.input_controller
            .apply(&*self.conn, &mut self.settings.input);
        if self.settings_visible
            && self.settings.tab == SettingsTab::Shortcuts
            && !self.browse_list()
        {
            self.redraw_settings()?;
        }
        Ok(true)
    }
    pub(crate) fn finish_input_drag(&mut self, root_x: i16) -> AnyResult<()> {
        if self.settings.input.dragging.is_none() {
            return Ok(());
        }
        if !self.input_drag_context() {
            self.settings.input.dragging = None;
            return Ok(());
        }
        // Motion may be coalesced with an immediate button release. Commit the
        // release position while the drag is still active, then apply once.
        let (settings_x, _, _, _) = self.settings_geometry();
        self.set_input_from_slider(i32::from(root_x) - i32::from(settings_x))?;
        if self.settings.input.dragging.take().is_some() {
            self.input_controller.pending = Some(Instant::now());
            self.poll_pointer_settings()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_session_starts_with_moderate_pointer_and_low_scroll() {
        let mut previous = InputState::default();
        previous.speeds = Speeds {
            pointer: -90,
            scroll: 300,
        };
        let fresh = InputState::default();
        assert_eq!(
            fresh.speeds,
            Speeds {
                pointer: 25,
                scroll: 60
            }
        );
        assert_ne!(fresh.speeds, previous.speeds);
        assert!(fresh.dragging.is_none());
    }
    #[test]
    fn sliders_keep_endpoints_and_default_speed_reachable() {
        for control in [Control::Pointer, Control::Scroll] {
            let mut s = Speeds::default();
            s.set_fraction(control, s.fraction(control));
            assert_eq!(s, Speeds::default());
            s.set_fraction(control, -10.0);
            assert_eq!(s.fraction(control), 0.0);
            s.set_fraction(control, 10.0);
            assert_eq!(s.fraction(control), 1.0);
        }
    }
    #[test]
    fn ignores_absolute_tablets_disabled_devices_and_master_pointers() {
        let axes = |mode| {
            (0..2)
                .map(|number| xinput::DeviceClass {
                    len: 11,
                    sourceid: 9,
                    data: DeviceClassData::Valuator(xinput::DeviceClassDataValuator {
                        number,
                        label: 0,
                        min: xinput::Fp3232 {
                            integral: 0,
                            frac: 0,
                        },
                        max: xinput::Fp3232 {
                            integral: 0,
                            frac: 0,
                        },
                        value: xinput::Fp3232 {
                            integral: 0,
                            frac: 0,
                        },
                        resolution: 0,
                        mode,
                    }),
                })
                .collect()
        };
        let mut device = xinput::XIDeviceInfo {
            deviceid: 9,
            type_: DeviceType::SLAVE_POINTER,
            attachment: 2,
            enabled: true,
            name: b"pointer".to_vec(),
            classes: axes(ValuatorMode::RELATIVE),
        };
        assert!(relative_pointer(&device));
        device.classes = axes(ValuatorMode::ABSOLUTE);
        assert!(!relative_pointer(&device));
        device.classes = axes(ValuatorMode::RELATIVE);
        device.enabled = false;
        assert!(!relative_pointer(&device));
        device.enabled = true;
        device.type_ = DeviceType::MASTER_POINTER;
        assert!(!relative_pointer(&device));
    }
    #[test]
    fn xorg_fallback_uses_device_baseline_and_respects_driver_limits() {
        assert_eq!(fallback_distance(30, 60), 50);
        assert_eq!(fallback_distance(15, 60), 25);
        assert_eq!(fallback_distance(30, 25), 50);
        assert_eq!(fallback_distance(30, 300), 10);
        assert_eq!(fallback_distance(15, 100), 15);
    }
}

impl Aurora {
    pub(crate) fn keyboard_scroll_max(&self) -> i32 {
        (CONTENT_BOTTOM - (i32::from(self.settings_geometry().3) - 16)).max(0)
    }
    fn input_slider_bounds(&self) -> (i32, i32) {
        let sx = SIDEBAR_WIDTH + 24;
        (
            sx + 18,
            (i32::from(self.settings_geometry().2) - sx - 60).max(40),
        )
    }
    fn input_drag_context(&self) -> bool {
        self.settings_visible && self.settings.tab == SettingsTab::Shortcuts && !self.browse_list()
    }
    pub(crate) fn set_input_from_slider(&mut self, x: i32) -> AnyResult<()> {
        if !self.input_drag_context() {
            self.settings.input.dragging = None;
            return Ok(());
        }
        let Some(control) = self.settings.input.dragging else {
            return Ok(());
        };
        let (left, width) = self.input_slider_bounds();
        let before = self.settings.input.speeds;
        self.settings
            .input
            .speeds
            .set_fraction(control, (x - left) as f32 / width as f32);
        if self.settings.input.speeds != before {
            self.input_controller.schedule_apply();
            self.redraw_settings()?;
        }
        Ok(())
    }
    pub(crate) fn draw_keyboard_tab(&self, c: &mut Canvas) {
        let sx = SIDEBAR_WIDTH + 24;
        let card_w = i32::from(c.width) - sx - 24;
        c.draw_text(&self.bold, "Keyboard", sx, 22, 24.0, INK);
        c.draw_text(
            &self.regular,
            "Pointer, touchpad and keyboard shortcuts.",
            sx,
            54,
            13.0,
            MUTED,
        );
        let offset = self.settings.scroll.clamp(0, self.keyboard_scroll_max());
        let mut content = c.clone();
        let (left, width) = self.input_slider_bounds();
        for (control, label, value, sy, status) in [
            (
                Control::Pointer,
                "Pointer speed",
                format!("{}%", (self.settings.input.speeds.pointer + 100 + 1) / 2),
                POINTER_Y,
                &self.settings.input.pointer_status,
            ),
            (
                Control::Scroll,
                "Scroll speed",
                format!(
                    "{:.2}×",
                    f32::from(self.settings.input.speeds.scroll) / 100.0
                ),
                SCROLL_Y,
                &self.settings.input.scroll_status,
            ),
        ] {
            let y = sy - offset;
            content.draw_round_rect(sx, y - 49, card_w, 90, 12, Color::rgba(255, 255, 255, 115));
            content.draw_text(&self.bold, label, sx + 16, y - 37, 15.0, INK);
            let vw = crate::canvas::measure_text(&self.bold, &value, 13.0);
            content.draw_text(
                &self.bold,
                &value,
                sx + card_w - 17 - vw,
                y - 35,
                13.0,
                MINT_DARK,
            );
            content.draw_round_rect(left, y - 3, width, 6, 3, Color::rgb(211, 225, 231));
            let fill = (width as f32 * self.settings.input.speeds.fraction(control)).round() as i32;
            content.draw_round_rect(left, y - 3, fill.max(1), 6, 3, MINT_DARK);
            content.draw_circle(left + fill, y, 9, Color::rgb(249, 253, 254));
            content.draw_circle(left + fill, y, 6, MINT_DARK);
            content.draw_text(&self.regular, "Slow", left, y + 13, 11.0, MUTED);
            content.draw_text(
                &self.regular,
                "Fast",
                left + width - 24,
                y + 13,
                11.0,
                MUTED,
            );
            content.draw_text(
                &self.regular,
                &crate::textutil::compact(status, ((card_w - 30) / 6).max(10) as usize),
                sx + 15,
                y + 27,
                11.0,
                MUTED,
            );
        }
        content.draw_round_rect(
            sx + card_w - 126,
            293 - offset,
            126,
            29,
            8,
            Color::rgb(221, 240, 237),
        );
        content.draw_text_center(
            &self.bold,
            "Reset speeds",
            sx + card_w - 63,
            301 - offset,
            12.0,
            MINT_DARK,
        );
        content.draw_text(
            &self.regular,
            "Speeds reset when Aurora starts.",
            sx + 2,
            331 - offset,
            12.0,
            MUTED,
        );
        let tap_y = TAP_ROW_Y - offset;
        content.draw_round_rect(
            sx,
            tap_y,
            card_w,
            TAP_ROW_HEIGHT,
            12,
            Color::rgba(255, 255, 255, 115),
        );
        content.draw_text(&self.bold, "Tap to click", sx + 16, tap_y + 9, 15.0, INK);
        crate::draw_settings::draw_switch(
            &mut content,
            sx + card_w - 56,
            tap_y + 15,
            self.settings.input.tap_to_click,
        );
        let tap_status = crate::textutil::compact(
            &self.settings.input.tap_status,
            ((card_w - 84) / 6).max(8) as usize,
        );
        content.draw_text(&self.regular, &tap_status, sx + 16, tap_y + 32, 11.0, MUTED);
        content.draw_text(
            &self.bold,
            "Keyboard shortcuts",
            sx + 2,
            416 - offset,
            15.0,
            INK,
        );
        for (index, (_, label)) in SHORTCUT_ACTIONS.iter().enumerate() {
            let y = SHORTCUT_TOP + index as i32 * SHORTCUT_STRIDE - offset;
            let capturing = self.settings.shortcut_capture == Some(index);
            content.draw_round_rect(
                sx,
                y,
                card_w,
                38,
                10,
                if capturing {
                    Color::rgba(188, 224, 255, 235)
                } else {
                    Color::rgba(255, 255, 255, 130)
                },
            );
            let value = if capturing {
                "Press keys…".to_owned()
            } else {
                format_shortcut(shortcut_by_index(&self.settings.shortcuts, index))
            };
            let badge_w = crate::canvas::measure_text(&self.bold, &value, 12.0) + 20;
            let badge_x = sx + card_w - 14 - badge_w;
            let label_limit = ((badge_x - sx - 22) / 7).max(3) as usize;
            content.draw_text(
                &self.regular,
                &crate::textutil::compact(label, label_limit),
                sx + 14,
                y + 12,
                13.0,
                INK,
            );
            content.draw_round_rect(
                badge_x,
                y + 6,
                badge_w,
                26,
                8,
                Color::rgba(224, 236, 242, 220),
            );
            content.draw_text(
                &self.bold,
                &value,
                badge_x + 10,
                y + 11,
                12.0,
                if capturing { BLUE } else { MINT_DARK },
            );
        }
        content.draw_text(
            &self.regular,
            "Click a shortcut, then press Ctrl, Alt or Super + a key.",
            sx + 2,
            628 - offset,
            11.5,
            MUTED,
        );
        content.draw_text(
            &self.regular,
            "Esc cancels while recording.",
            sx + 2,
            647 - offset,
            11.5,
            MUTED,
        );
        // Copy only the content viewport: the fixed header and sidebar retain
        // their original background even when rows scroll underneath them.
        let x0 = ((sx - 2) as f32 * c.s).round().max(0.0) as usize;
        let x1 = ((i32::from(c.width) - 16) as f32 * c.s)
            .round()
            .min(f32::from(c.pw)) as usize;
        let y0 = (CONTENT_TOP as f32 * c.s).round() as usize;
        let y1 = ((i32::from(c.height) - 16) as f32 * c.s)
            .round()
            .min(f32::from(c.ph)) as usize;
        for y in y0.min(usize::from(c.ph))..y1 {
            let begin = (y * usize::from(c.pw) + x0) * 4;
            let end = (y * usize::from(c.pw) + x1) * 4;
            c.data[begin..end].copy_from_slice(&content.data[begin..end]);
        }
        let max = self.keyboard_scroll_max();
        if max > 0 {
            let height = i32::from(c.height) - CONTENT_TOP - 18;
            let thumb = (height * height / (height + max)).max(28);
            let y = CONTENT_TOP + (height - thumb) * offset / max;
            c.draw_round_rect(
                i32::from(c.width) - 12,
                CONTENT_TOP,
                3,
                height,
                1,
                Color::rgba(176, 198, 210, 80),
            );
            c.draw_round_rect(
                i32::from(c.width) - 12,
                y,
                3,
                thumb,
                1,
                Color::rgba(29, 145, 137, 160),
            );
        }
    }
    pub(crate) fn input_slider_at(&self, x: i32, y: i32) -> bool {
        let sy = y + self.settings.scroll;
        let (left, width) = self.input_slider_bounds();
        (left - 12..=left + width + 12).contains(&x)
            && [POINTER_Y, SCROLL_Y].iter().any(|cy| (cy - 14..=cy + 14).contains(&sy))
    }

    pub(crate) fn handle_keyboard_click(&mut self, x: i32, y: i32) -> AnyResult<()> {
        if y < CONTENT_TOP || y >= i32::from(self.settings_geometry().3) - 16 {
            return Ok(());
        }
        let sy = y + self.settings.scroll;
        let sx = SIDEBAR_WIDTH + 24;
        let card_w = i32::from(self.settings_geometry().2) - sx - 24;
        let (left, width) = self.input_slider_bounds();
        for (control, cy) in [(Control::Pointer, POINTER_Y), (Control::Scroll, SCROLL_Y)] {
            if (left - 12..=left + width + 12).contains(&x) && (cy - 14..=cy + 14).contains(&sy) {
                self.settings.shortcut_capture = None;
                self.settings.input.dragging = Some(control);
                return self.set_input_from_slider(x);
            }
        }
        if (sx + card_w - 126..=sx + card_w).contains(&x) && (293..=322).contains(&sy) {
            self.settings.input.speeds = Speeds::default();
            self.settings.input.dragging = None;
            self.settings.shortcut_capture = None;
            self.input_controller.pending = Some(Instant::now());
            self.poll_pointer_settings()?;
            return self.redraw_settings();
        }
        if (sx..sx + card_w).contains(&x) && (TAP_ROW_Y..TAP_ROW_Y + TAP_ROW_HEIGHT).contains(&sy) {
            self.settings.shortcut_capture = None;
            let previous = self.settings.input.tap_to_click;
            self.settings.input.tap_to_click = !previous;
            if let Err(error) = crate::system::save_app_commands(&self.settings) {
                self.settings.input.tap_to_click = previous;
                self.settings.input.tap_status = "Could not save touchpad preference".into();
                eprintln!("aurora-wm: saving tap to click: {error}");
            } else {
                self.input_controller
                    .apply_tapping(&*self.conn, &mut self.settings.input);
            }
            return self.redraw_settings();
        }
        for index in 0..SHORTCUT_ACTIONS.len() {
            let row_y = SHORTCUT_TOP + index as i32 * SHORTCUT_STRIDE;
            if (sx..=sx + card_w).contains(&x) && (row_y..row_y + 38).contains(&sy) {
                self.settings.shortcut_capture = Some(index);
                self.conn.set_input_focus(
                    x11rb::protocol::xproto::InputFocus::POINTER_ROOT,
                    self.ui.settings,
                    x11rb::CURRENT_TIME,
                )?;
                return self.redraw_settings();
            }
        }
        if self.settings.shortcut_capture.take().is_some() {
            self.redraw_settings()?;
        }
        Ok(())
    }
}
