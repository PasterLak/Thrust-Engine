use super::{Button, GAMEPADS, GamepadState, Motors, Rumble};
use std::ffi::{c_int, c_ulong};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

const DEVICES: &str = "/dev/input";
const CLASS: &str = "/sys/class/input";
const SCAN_PAUSE: Duration = Duration::from_secs(1);
const OPEN_RETRIES: u32 = 10;

const O_NONBLOCK: c_int = 0o4000;
const O_CLOEXEC: c_int = 0o2000000;

const STAMP: usize = 2 * size_of::<usize>();
const EVENT: usize = STAMP + 8;
const BATCH: usize = 32;

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
const EV_FF: u16 = 0x15;
const SYN_DROPPED: u16 = 3;
const KEY_BYTES: usize = 96;
const BTN_SOUTH: u16 = 0x130;

const FF_RUMBLE: u16 = 0x50;
const EFFECT: usize = 40 + size_of::<usize>();
const EFFECT_MILLISECONDS: u16 = 1000;

const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const ABS_Z: u16 = 0x02;
const ABS_RX: u16 = 0x03;
const ABS_RY: u16 = 0x04;
const ABS_RZ: u16 = 0x05;
const ABS_GAS: u16 = 0x09;
const ABS_BRAKE: u16 = 0x0a;
const ABS_HAT_X: u16 = 0x10;
const ABS_HAT_Y: u16 = 0x11;

const SONY: u32 = 0x054c;
const NINTENDO: u32 = 0x057e;

const LEFT_X: usize = 0;
const LEFT_Y: usize = 1;
const RIGHT_X: usize = 2;
const RIGHT_Y: usize = 3;
const LEFT_TRIGGER: usize = 4;
const RIGHT_TRIGGER: usize = 5;
const HAT_X: usize = 6;
const HAT_Y: usize = 7;
const AXES: usize = 8;

const BUTTONS: [(u16, Button); 17] = [
    (BTN_SOUTH, Button::South),
    (0x131, Button::East),
    (0x133, Button::North),
    (0x134, Button::West),
    (0x136, Button::LeftShoulder),
    (0x137, Button::RightShoulder),
    (0x138, Button::LeftTrigger),
    (0x139, Button::RightTrigger),
    (0x13a, Button::Select),
    (0x13b, Button::Start),
    (0x13c, Button::Guide),
    (0x13d, Button::LeftStick),
    (0x13e, Button::RightStick),
    (0x220, Button::PadUp),
    (0x221, Button::PadDown),
    (0x222, Button::PadLeft),
    (0x223, Button::PadRight),
];

#[allow(unsafe_code)]
fn control(file: &File, request: c_ulong, data: &mut [u8]) -> bool {
    unsafe extern "C" {
        fn ioctl(file: c_int, request: c_ulong, ...) -> c_int;
    }
    unsafe { ioctl(file.as_raw_fd(), request, data.as_mut_ptr()) >= 0 }
}

fn query(file: &File, number: u8, answer: &mut [u8]) -> bool {
    control(file, read_request(number, answer.len()), answer)
}

const fn effect_request() -> c_ulong {
    (1 << 30) | ((EFFECT as c_ulong) << 16) | ((b'E' as c_ulong) << 8) | 0x80
}

fn effect(id: i16, [strong, weak]: [u16; 2]) -> [u8; EFFECT] {
    let mut bytes = [0; EFFECT];
    for (at, value) in [
        (0, FF_RUMBLE),
        (2, id as u16),
        (10, EFFECT_MILLISECONDS),
        (16, strong),
        (18, weak),
    ] {
        bytes[at..at + 2].copy_from_slice(&value.to_ne_bytes());
    }
    bytes
}

fn play(id: i16, on: bool) -> [u8; EVENT] {
    let mut bytes = [0; EVENT];
    bytes[STAMP..STAMP + 2].copy_from_slice(&EV_FF.to_ne_bytes());
    bytes[STAMP + 2..STAMP + 4].copy_from_slice(&id.to_ne_bytes());
    bytes[STAMP + 4..].copy_from_slice(&i32::from(on).to_ne_bytes());
    bytes
}

fn read_request(number: u8, size: usize) -> c_ulong {
    (2 << 30) | ((size as c_ulong) << 16) | (c_ulong::from(b'E') << 8) | c_ulong::from(number)
}

fn has_bit(capabilities: &str, bit: u16) -> bool {
    let width = usize::BITS as usize;
    capabilities
        .split_whitespace()
        .rev()
        .nth(usize::from(bit) / width)
        .and_then(|word| usize::from_str_radix(word, 16).ok())
        .is_some_and(|word| word >> (usize::from(bit) % width) & 1 == 1)
}

#[derive(Clone, Copy, Default)]
struct Axis {
    code: Option<u16>,
    low: i32,
    high: i32,
    value: f32,
}

impl Axis {
    fn set(&mut self, value: i32) {
        let span = (self.high as f32 - self.low as f32).max(1.0);
        self.value = ((value as f32 - self.low as f32) / span).clamp(0.0, 1.0);
    }

    fn centered(&self) -> f32 {
        if self.code.is_some() {
            self.value * 2.0 - 1.0
        } else {
            0.0
        }
    }
}

fn layout(has: impl Fn(u16) -> bool) -> [Option<u16>; AXES] {
    let first = |codes: &[u16]| codes.iter().copied().find(|&code| has(code));
    let (right, triggers) = if has(ABS_RX) && has(ABS_RY) {
        (
            [ABS_RX, ABS_RY],
            [first(&[ABS_Z, ABS_BRAKE]), first(&[ABS_RZ, ABS_GAS])],
        )
    } else {
        ([ABS_Z, ABS_RZ], [first(&[ABS_BRAKE]), first(&[ABS_GAS])])
    };
    [
        first(&[ABS_X]),
        first(&[ABS_Y]),
        first(&right[..1]),
        first(&right[1..]),
        triggers[0],
        triggers[1],
        first(&[ABS_HAT_X]),
        first(&[ABS_HAT_Y]),
    ]
}

struct Decoder {
    by_place: bool,
    axes: [Axis; AXES],
    held: GamepadState,
    tapped: GamepadState,
    dropped: bool,
}

impl Decoder {
    fn new(vendor: u32, codes: [Option<u16>; AXES]) -> Self {
        Self {
            by_place: matches!(vendor, SONY | NINTENDO),
            axes: codes.map(|code| Axis {
                code,
                ..Axis::default()
            }),
            held: GamepadState::default(),
            tapped: GamepadState::default(),
            dropped: false,
        }
    }

    fn button(&mut self, code: u16, down: bool) {
        let Some(&(_, button)) = BUTTONS.iter().find(|(known, _)| *known == code) else {
            return;
        };
        let button = match button {
            Button::North if !self.by_place => Button::West,
            Button::West if !self.by_place => Button::North,
            other => other,
        };
        self.held.set(button, down);
        if down {
            self.tapped.set(button, true);
        }
    }

    fn event(&mut self, kind: u16, code: u16, value: i32) {
        match kind {
            EV_KEY => self.button(code, value != 0),
            EV_ABS => {
                if let Some(axis) = self.axes.iter_mut().find(|axis| axis.code == Some(code)) {
                    axis.set(value);
                }
            }
            EV_SYN if code == SYN_DROPPED => self.dropped = true,
            _ => {}
        }
    }

    fn events(&mut self, bytes: &[u8]) {
        for event in bytes.as_chunks::<EVENT>().0 {
            let [k0, k1, c0, c1, v0, v1, v2, v3] = event[STAMP..] else {
                continue;
            };
            self.event(
                u16::from_ne_bytes([k0, k1]),
                u16::from_ne_bytes([c0, c1]),
                i32::from_ne_bytes([v0, v1, v2, v3]),
            );
        }
    }

    fn take(&mut self) -> GamepadState {
        let axis = |index: usize| self.axes[index].centered();
        let mut state = self.held;
        state.buttons |= self.tapped.buttons;
        state.left = [axis(LEFT_X), -axis(LEFT_Y)];
        state.right = [axis(RIGHT_X), -axis(RIGHT_Y)];
        for (side, button) in [Button::LeftTrigger, Button::RightTrigger]
            .into_iter()
            .enumerate()
        {
            let axis = &self.axes[[LEFT_TRIGGER, RIGHT_TRIGGER][side]];
            if axis.code.is_some() {
                state.triggers[side] = axis.value;
                state.set(button, false);
            } else {
                state.triggers[side] = f32::from(u8::from(state.buttons & button.bit() != 0));
            }
        }
        let hat = [axis(HAT_X), axis(HAT_Y)];
        for (down, button) in [
            (hat[0] < -0.5, Button::PadLeft),
            (hat[0] > 0.5, Button::PadRight),
            (hat[1] < -0.5, Button::PadUp),
            (hat[1] > 0.5, Button::PadDown),
        ] {
            if down {
                state.set(button, true);
            }
        }
        self.tapped = GamepadState::default();
        state
    }
}

struct Device {
    name: String,
    file: File,
    decoder: Decoder,
    motors: Option<Motors>,
    effect: i16,
}

enum Found {
    Other,
    Closed,
    Gamepad(Box<Device>),
}

impl Device {
    fn open(name: &str) -> Found {
        let about = |file: &str| {
            fs::read_to_string(Path::new(CLASS).join(name).join("device").join(file)).unwrap_or_default()
        };
        if !has_bit(&about("capabilities/key"), BTN_SOUTH) {
            return Found::Other;
        }
        let open = |write: bool| {
            OpenOptions::new()
                .read(true)
                .write(write)
                .custom_flags(O_NONBLOCK | O_CLOEXEC)
                .open(Path::new(DEVICES).join(name))
                .ok()
                .map(|file| (file, write))
        };
        let Some((file, writable)) = open(true).or_else(|| open(false)) else {
            return Found::Closed;
        };
        let shakes = writable && has_bit(&about("capabilities/ff"), FF_RUMBLE);
        let vendor = u32::from_str_radix(about("id/vendor").trim(), 16).unwrap_or(0);
        let axes = about("capabilities/abs");
        let mut device = Self {
            name: name.to_owned(),
            file,
            decoder: Decoder::new(vendor, layout(|code| has_bit(&axes, code))),
            motors: shakes.then(Motors::default),
            effect: -1,
        };
        device.sync();
        device.decoder.tapped = GamepadState::default();
        Found::Gamepad(Box::new(device))
    }

    fn sync(&mut self) {
        let mut keys = [0; KEY_BYTES];
        if query(&self.file, 0x18, &mut keys) {
            for (code, _) in BUTTONS {
                let down = keys[usize::from(code) / 8] >> (code % 8) & 1 == 1;
                self.decoder.button(code, down);
            }
        }
        for axis in &mut self.decoder.axes {
            let Some(code) = axis.code else { continue };
            let mut answer = [0; 24];
            if query(&self.file, 0x40 + code as u8, &mut answer) {
                let number = |at: usize| {
                    i32::from_ne_bytes([answer[at], answer[at + 1], answer[at + 2], answer[at + 3]])
                };
                (axis.low, axis.high) = (number(4), number(8));
                axis.set(number(0));
            } else {
                axis.code = None;
            }
        }
    }

    fn rumble(&mut self, wanted: Rumble) {
        let Some(motors) = &mut self.motors else { return };
        let Some(levels) = motors.change(wanted, Instant::now()) else {
            return;
        };
        let on = levels != [0; 2];
        if on {
            let mut bytes = effect(self.effect, levels);
            if !control(&self.file, effect_request(), &mut bytes) {
                self.motors = None;
                return;
            }
            self.effect = i16::from_ne_bytes([bytes[2], bytes[3]]);
        }
        let _ = self.file.write(&play(self.effect, on));
    }

    fn poll(&mut self) -> Option<GamepadState> {
        let mut bytes = [0; EVENT * BATCH];
        loop {
            match self.file.read(&mut bytes) {
                Ok(0) => return None,
                Ok(count) => {
                    self.decoder.events(&bytes[..count]);
                    if count < bytes.len() {
                        break;
                    }
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                Err(_) => return None,
            }
        }
        if self.decoder.dropped {
            self.decoder.dropped = false;
            self.sync();
        }
        Some(self.decoder.take())
    }
}

#[derive(Default)]
pub(crate) struct Pads {
    devices: [Option<Box<Device>>; GAMEPADS],
    next_scan: Option<Instant>,
    changed: Option<SystemTime>,
    retries: u32,
}

impl Pads {
    pub(crate) fn poll(&mut self) -> [Option<GamepadState>; GAMEPADS] {
        let now = Instant::now();
        if self.next_scan.is_none_or(|next| now >= next) {
            self.next_scan = Some(now + SCAN_PAUSE);
            self.look_for_changes();
        }
        let mut states = [None; GAMEPADS];
        for (state, slot) in states.iter_mut().zip(&mut self.devices) {
            *state = slot.as_mut().and_then(|device| device.poll());
            if state.is_none() && slot.is_some() {
                *slot = None;
                self.retries = 1;
            }
        }
        states
    }

    pub(crate) fn rumble(&mut self, slot: usize, wanted: Rumble) {
        if let Some(device) = &mut self.devices[slot] {
            device.rumble(wanted);
        }
    }

    fn look_for_changes(&mut self) {
        let changed = fs::metadata(DEVICES).and_then(|data| data.modified()).ok();
        if changed != self.changed {
            self.changed = changed;
            self.retries = OPEN_RETRIES;
        }
        if self.retries > 0 {
            self.retries = if self.scan() { 0 } else { self.retries - 1 };
        }
    }

    fn scan(&mut self) -> bool {
        let Ok(entries) = fs::read_dir(DEVICES) else {
            return true;
        };
        let mut complete = true;
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str().filter(|name| name.starts_with("event")) else {
                continue;
            };
            if self.devices.iter().flatten().any(|device| device.name == name) {
                continue;
            }
            let Some(slot) = self.devices.iter_mut().find(|slot| slot.is_none()) else {
                return true;
            };
            match Device::open(name) {
                Found::Gamepad(device) => *slot = Some(device),
                Found::Closed => complete = false,
                Found::Other => {}
            }
        }
        complete
    }
}

#[cfg(test)]
#[path = "evdev_tests.rs"]
mod tests;
