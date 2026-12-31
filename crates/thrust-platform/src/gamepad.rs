#[cfg(target_os = "linux")]
#[path = "gamepad/evdev.rs"]
mod backend;
#[cfg(windows)]
#[path = "gamepad/xinput.rs"]
mod backend;
#[cfg(any(target_os = "macos", target_os = "ios"))]
#[path = "gamepad/controller.rs"]
mod backend;
#[cfg(target_family = "wasm")]
#[path = "gamepad/web.rs"]
mod backend;
#[cfg(not(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "ios",
    target_family = "wasm",
    windows
)))]
#[path = "gamepad/none.rs"]
mod backend;
#[cfg(windows)]
mod foreign;

pub(crate) use backend::Pads;

use std::time::{Duration, Instant};

pub const GAMEPADS: usize = 4;

const STICK_REST: f32 = 0.2;
const STICK_FULL: f32 = 0.95;
const STUCK: f32 = 0.5;
const STUCK_REST: f32 = 0.08;
const TRIGGER_REST: f32 = 0.06;
const TRIGGER_PRESS: f32 = 0.35;
const TILT: f32 = 0.6;
const TILT_BACK: f32 = 0.4;
const RUMBLE_STEPS: f32 = 15.0;
const RUMBLE_REFRESH: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u32)]
pub enum Button {
    South,
    East,
    West,
    North,
    LeftShoulder,
    RightShoulder,
    LeftTrigger,
    RightTrigger,
    Select,
    Start,
    Guide,
    LeftStick,
    RightStick,
    PadUp,
    PadDown,
    PadLeft,
    PadRight,
    TiltUp,
    TiltDown,
    TiltLeft,
    TiltRight,
}

impl Button {
    const fn bit(self) -> u32 {
        1 << self as u32
    }
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct GamepadState {
    buttons: u32,
    pub left: [f32; 2],
    pub right: [f32; 2],
    pub triggers: [f32; 2],
}

impl GamepadState {
    pub fn set(&mut self, button: Button, down: bool) {
        if down {
            self.buttons |= button.bit();
        } else {
            self.buttons &= !button.bit();
        }
    }

    #[must_use]
    pub fn with(mut self, button: Button) -> Self {
        self.set(button, true);
        self
    }

    fn settled(mut self) -> Self {
        self.left = settle(self.left);
        self.right = settle(self.right);
        for (value, button) in self
            .triggers
            .iter_mut()
            .zip([Button::LeftTrigger, Button::RightTrigger])
        {
            if *value < TRIGGER_REST {
                *value = 0.0;
            }
            if *value > TRIGGER_PRESS {
                self.buttons |= button.bit();
            }
        }
        self
    }
}

fn settle(stick: [f32; 2]) -> [f32; 2] {
    let length = stick[0].hypot(stick[1]);
    if length <= STICK_REST {
        return [0.0; 2];
    }
    let reach = ((length - STICK_REST) / (STICK_FULL - STICK_REST)).min(1.0);
    stick.map(|value| value / length * reach)
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Rumble {
    pub strong: f32,
    pub weak: f32,
}

impl Rumble {
    fn levels(self) -> [u16; 2] {
        let whole = f32::from(u16::MAX);
        [self.strong, self.weak]
            .map(|value| ((value.clamp(0.0, 1.0) * RUMBLE_STEPS).round() / RUMBLE_STEPS * whole) as u16)
    }
}

#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
#[derive(Default)]
struct Motors {
    levels: [u16; 2],
    sent: Option<Instant>,
}

#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
impl Motors {
    fn change(&mut self, wanted: Rumble, now: Instant) -> Option<[u16; 2]> {
        let levels = wanted.levels();
        let old = self.sent.is_none_or(|sent| now - sent >= RUMBLE_REFRESH);
        if levels == self.levels && (levels == [0; 2] || !old) {
            return None;
        }
        (self.levels, self.sent) = (levels, Some(now));
        Some(levels)
    }
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Gamepad {
    state: GamepadState,
    pressed: u32,
    ignored: u32,
    found: Option<[[f32; 2]; 2]>,
}

impl Gamepad {
    pub fn held(&self, button: Button) -> bool {
        self.state.buttons & button.bit() != 0
    }

    pub fn pressed(&self, button: Button) -> bool {
        self.pressed & button.bit() != 0
    }

    pub fn left(&self) -> [f32; 2] {
        self.state.left
    }

    pub fn right(&self) -> [f32; 2] {
        self.state.right
    }

    pub fn triggers(&self) -> [f32; 2] {
        self.state.triggers
    }

    fn calm(&mut self, mut state: GamepadState) -> GamepadState {
        let found = *self.found.get_or_insert([state.left, state.right]);
        for (stick, first) in [&mut state.left, &mut state.right].into_iter().zip(found) {
            let near = (stick[0] - first[0]).hypot(stick[1] - first[1]) < STUCK_REST;
            if near && first[0].hypot(first[1]) < STUCK {
                *stick = [0.0; 2];
            }
        }
        state.settled()
    }

    pub(crate) fn update(&mut self, state: GamepadState) {
        let mut state = self.calm(state);
        self.tilt(&mut state);
        self.ignored &= state.buttons;
        state.buttons &= !self.ignored;
        self.pressed |= state.buttons & !self.state.buttons;
        self.state = state;
    }

    fn tilt(&self, state: &mut GamepadState) {
        let [x, y] = state.left;
        for (button, along, across) in [
            (Button::TiltUp, y, x),
            (Button::TiltDown, -y, x),
            (Button::TiltLeft, -x, y),
            (Button::TiltRight, x, y),
        ] {
            let need = if self.held(button) { TILT_BACK } else { TILT };
            state.set(button, along > need && along > across.abs());
        }
    }

    pub(crate) fn mute(&mut self, state: GamepadState) {
        let mut state = self.calm(state);
        self.tilt(&mut state);
        *self = Self {
            ignored: state.buttons,
            found: self.found,
            ..Self::default()
        };
    }

    pub(crate) fn end_frame(&mut self) {
        self.pressed = 0;
    }

    pub(crate) fn active(&self) -> bool {
        self.pressed != 0 || self.state.left != [0.0; 2] || self.state.right != [0.0; 2]
    }

    pub(crate) fn join(&mut self, other: &Self) {
        let stronger = |first: [f32; 2], second: [f32; 2]| {
            if second[0].hypot(second[1]) > first[0].hypot(first[1]) {
                second
            } else {
                first
            }
        };
        self.pressed |= other.pressed;
        self.state.buttons |= other.state.buttons;
        self.state.left = stronger(self.state.left, other.state.left);
        self.state.right = stronger(self.state.right, other.state.right);
        for (value, other) in self.state.triggers.iter_mut().zip(other.state.triggers) {
            *value = value.max(other);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sticks_rest_in_the_middle_and_reach_the_edge() {
        assert_eq!(settle([0.12, -0.15]), [0.0; 2]);
        let [x, y] = settle([0.7, 0.7]);
        assert!((x.hypot(y) - 1.0).abs() < 1e-5 && x == y);
        let [x, _] = settle([0.21, 0.0]);
        assert!(x > 0.0 && x < 0.05);
    }

    #[test]
    fn motors_are_told_changes_and_reminded_while_they_run() {
        let mut motors = Motors::default();
        let start = Instant::now();
        let at = |milliseconds| start + Duration::from_millis(milliseconds);
        let half = Rumble {
            strong: 2.0,
            weak: 0.5,
        };
        assert_eq!(motors.change(Rumble::default(), at(0)), None);
        assert_eq!(motors.change(half, at(0)), Some([65535, 34952]));
        assert_eq!(motors.change(half, at(100)), None);
        assert_eq!(motors.change(half, at(600)), Some([65535, 34952]));
        assert_eq!(motors.change(Rumble::default(), at(610)), Some([0; 2]));
        assert_eq!(motors.change(Rumble::default(), at(5000)), None);
    }

    #[test]
    fn triggers_work_as_axis_and_as_button() {
        let mut pad = Gamepad::default();
        pad.update(GamepadState {
            triggers: [0.5, 0.02],
            ..GamepadState::default()
        });
        assert!(pad.held(Button::LeftTrigger) && !pad.held(Button::RightTrigger));
        assert_eq!(pad.triggers(), [0.5, 0.0]);
    }

    #[test]
    fn a_tilted_stick_is_a_button_until_it_is_well_back() {
        let mut pad = Gamepad::default();
        for (reach, down) in [(0.55, false), (0.9, true), (0.55, true), (0.3, false)] {
            pad.update(GamepadState {
                left: [0.0, reach],
                ..GamepadState::default()
            });
            assert_eq!(pad.held(Button::TiltUp), down, "{reach}");
        }
    }

    #[test]
    fn a_stick_stuck_beside_its_middle_rests_there() {
        let mut pad = Gamepad::default();
        let at = |y| GamepadState {
            left: [-0.02, y],
            ..GamepadState::default()
        };
        pad.update(at(-0.32));
        assert!(pad.left() == [0.0; 2] && !pad.active());
        pad.update(at(-1.0));
        assert!(pad.left()[1] < -0.9);
        pad.update(at(0.4));
        assert!(pad.left()[1] > 0.1);
        pad.mute(at(-1.0));
        pad.update(at(-0.35));
        assert_eq!(pad.left(), [0.0; 2]);
    }

    #[test]
    fn a_button_held_while_muted_has_to_be_pressed_again() {
        let mut pad = Gamepad::default();
        let south = GamepadState::default().with(Button::South);
        pad.mute(south);
        pad.update(south);
        assert!(!pad.held(Button::South) && !pad.pressed(Button::South));
        pad.update(GamepadState::default());
        pad.update(south);
        assert!(pad.held(Button::South) && pad.pressed(Button::South));
    }
}
