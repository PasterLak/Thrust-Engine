use super::foreign::ForeignPads;
use super::{Button, GAMEPADS, GamepadState, Motors, Rumble};
use std::time::{Duration, Instant};

const PROBE_PAUSE: Duration = Duration::from_millis(250);

const BUTTONS: [(u16, Button); 14] = [
    (0x0001, Button::PadUp),
    (0x0002, Button::PadDown),
    (0x0004, Button::PadLeft),
    (0x0008, Button::PadRight),
    (0x0010, Button::Start),
    (0x0020, Button::Select),
    (0x0040, Button::LeftStick),
    (0x0080, Button::RightStick),
    (0x0100, Button::LeftShoulder),
    (0x0200, Button::RightShoulder),
    (0x1000, Button::South),
    (0x2000, Button::East),
    (0x4000, Button::West),
    (0x8000, Button::North),
];

#[derive(Default)]
#[repr(C)]
struct Report {
    packet: u32,
    buttons: u16,
    triggers: [u8; 2],
    left: [i16; 2],
    right: [i16; 2],
}

#[link(name = "xinput1_4", kind = "raw-dylib")]
#[allow(unsafe_code)]
unsafe extern "system" {
    fn XInputGetState(slot: u32, report: *mut Report) -> u32;
    fn XInputSetState(slot: u32, speeds: *mut [u16; 2]) -> u32;
}

#[allow(unsafe_code)]
fn read(slot: usize) -> Option<GamepadState> {
    let mut report = Report::default();
    let code = unsafe { XInputGetState(slot as u32, &mut report) };
    (code == 0).then(|| translate(&report))
}

#[allow(unsafe_code)]
fn shake(slot: usize, mut levels: [u16; 2]) {
    unsafe { XInputSetState(slot as u32, &mut levels) };
}

fn translate(report: &Report) -> GamepadState {
    let stick = |axes: [i16; 2]| axes.map(|value| (f32::from(value) / 32767.0).max(-1.0));
    let mut state = GamepadState {
        left: stick(report.left),
        right: stick(report.right),
        triggers: report.triggers.map(|value| f32::from(value) / 255.0),
        ..GamepadState::default()
    };
    for (bit, button) in BUTTONS {
        state.set(button, report.buttons & bit != 0);
    }
    state
}

#[derive(Default)]
pub(crate) struct Pads {
    connected: [bool; GAMEPADS],
    probed: usize,
    next_probe: Option<Instant>,
    motors: [Motors; GAMEPADS],
    foreign: ForeignPads,
}

impl Pads {
    pub(crate) fn poll(&mut self) -> [Option<GamepadState>; GAMEPADS] {
        let now = Instant::now();
        if self.next_probe.is_none_or(|next| now >= next) {
            self.connected[self.probed] = true;
            self.probed = (self.probed + 1) % GAMEPADS;
            self.next_probe = Some(now + PROBE_PAUSE);
        }
        let mut states = [None; GAMEPADS];
        for (slot, state) in states.iter_mut().enumerate() {
            if self.connected[slot] {
                *state = read(slot);
                self.connected[slot] = state.is_some();
            }
        }
        self.foreign.fill(&mut states);
        states
    }

    pub(crate) fn rumble(&mut self, slot: usize, wanted: Rumble) {
        if !self.connected[slot] {
            self.motors[slot] = Motors::default();
        } else if let Some(levels) = self.motors[slot].change(wanted, Instant::now()) {
            shake(slot, levels);
        }
    }
}

impl Drop for Pads {
    fn drop(&mut self) {
        for (slot, motors) in self.motors.iter().enumerate() {
            if self.connected[slot] && motors.levels != [0; 2] {
                shake(slot, [0; 2]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_become_states() {
        let state = translate(&Report {
            buttons: 0x4010,
            triggers: [0, 255],
            left: [i16::MIN, i16::MAX],
            ..Report::default()
        });
        assert_eq!((state.left, state.triggers), ([-1.0, 1.0], [0.0, 1.0]));
        let expected = GamepadState::default().with(Button::West).with(Button::Start);
        assert_eq!(state.buttons, expected.buttons);
    }
}
