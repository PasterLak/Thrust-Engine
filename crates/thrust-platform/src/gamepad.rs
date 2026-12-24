#[cfg(target_os = "linux")]
#[path = "gamepad/evdev.rs"]
mod backend;
#[cfg(windows)]
#[path = "gamepad/xinput.rs"]
mod backend;
#[cfg(not(any(target_os = "linux", windows)))]
#[path = "gamepad/none.rs"]
mod backend;

pub(crate) use backend::Pads;

pub const GAMEPADS: usize = 4;

const STICK_REST: f32 = 0.2;
const STICK_FULL: f32 = 0.95;
const TRIGGER_REST: f32 = 0.06;
const TRIGGER_PRESS: f32 = 0.35;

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
pub struct Gamepad {
    state: GamepadState,
    pressed: u32,
    ignored: u32,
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

    pub(crate) fn update(&mut self, state: GamepadState) {
        let mut state = state.settled();
        self.ignored &= state.buttons;
        state.buttons &= !self.ignored;
        self.pressed |= state.buttons & !self.state.buttons;
        self.state = state;
    }

    pub(crate) fn mute(&mut self, state: GamepadState) {
        *self = Self {
            ignored: state.settled().buttons,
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
