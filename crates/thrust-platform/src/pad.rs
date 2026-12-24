use crate::Key;
use gilrs::{Axis, GamepadId, Gilrs};

const DEAD_ZONE: f32 = 0.14;
const FULL: f32 = 0.96;
const TRIGGER: f32 = 0.35;
const TILT: f32 = 0.6;
const TILT_BACK: f32 = 0.4;
const FIRST_REPEAT: f32 = 0.4;
const NEXT_REPEAT: f32 = 0.09;
const LOOK_SPEED: f32 = 1500.0;
const LOOK_STEEPNESS: f32 = 0.65;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(usize)]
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

pub(crate) const BUTTONS: usize = Button::TiltRight as usize + 1;

pub const DEFAULT_BUTTONS: &[(Button, Key)] = &[
    (Button::South, Key::Up),
    (Button::East, Key::Crouch),
    (Button::West, Key::Interact),
    (Button::LeftStick, Key::Sprint),
    (Button::RightTrigger, Key::Click),
    (Button::LeftTrigger, Key::SecondClick),
    (Button::Start, Key::Escape),
];

pub const MENU_BUTTONS: &[(Button, Key)] = &[
    (Button::PadUp, Key::MenuUp),
    (Button::PadDown, Key::MenuDown),
    (Button::PadLeft, Key::MenuLeft),
    (Button::PadRight, Key::MenuRight),
    (Button::TiltUp, Key::MenuUp),
    (Button::TiltDown, Key::MenuDown),
    (Button::TiltLeft, Key::MenuLeft),
    (Button::TiltRight, Key::MenuRight),
    (Button::South, Key::Accept),
    (Button::East, Key::Escape),
    (Button::Start, Key::Escape),
];

const PARTS: [(gilrs::Button, Button); 14] = [
    (gilrs::Button::South, Button::South),
    (gilrs::Button::East, Button::East),
    (gilrs::Button::West, Button::West),
    (gilrs::Button::North, Button::North),
    (gilrs::Button::LeftTrigger, Button::LeftShoulder),
    (gilrs::Button::RightTrigger, Button::RightShoulder),
    (gilrs::Button::Select, Button::Select),
    (gilrs::Button::Start, Button::Start),
    (gilrs::Button::LeftThumb, Button::LeftStick),
    (gilrs::Button::RightThumb, Button::RightStick),
    (gilrs::Button::DPadUp, Button::PadUp),
    (gilrs::Button::DPadDown, Button::PadDown),
    (gilrs::Button::DPadLeft, Button::PadLeft),
    (gilrs::Button::DPadRight, Button::PadRight),
];

#[derive(Clone, Copy, Default)]
pub(crate) struct Raw {
    pub down: [bool; BUTTONS],
    pub left: [f32; 2],
    pub right: [f32; 2],
    pub triggers: [f32; 2],
}

#[derive(Default)]
pub(crate) struct Pad {
    pub down: [bool; BUTTONS],
    pub pressed: [bool; BUTTONS],
    pub repeated: [bool; BUTTONS],
    pub stick: [f32; 2],
    pub look: [f32; 2],
    waits: [f32; BUTTONS],
}

fn round_zone([x, y]: [f32; 2]) -> [f32; 2] {
    let length = x.hypot(y);
    if length <= DEAD_ZONE {
        return [0.0; 2];
    }
    let share = ((length - DEAD_ZONE) / (FULL - DEAD_ZONE)).min(1.0) / length;
    [x * share, y * share]
}

impl Pad {
    pub fn update(&mut self, raw: &Raw, delta: f32) {
        let mut down = raw.down;
        for (button, value) in [
            (Button::LeftTrigger, raw.triggers[0]),
            (Button::RightTrigger, raw.triggers[1]),
        ] {
            down[button as usize] |= value > TRIGGER;
        }
        let [x, y] = raw.left;
        for (button, along, across) in [
            (Button::TiltUp, y, x),
            (Button::TiltDown, -y, x),
            (Button::TiltLeft, -x, y),
            (Button::TiltRight, x, y),
        ] {
            let slot = button as usize;
            let need = if self.down[slot] { TILT_BACK } else { TILT };
            down[slot] = along > need && along > across.abs();
        }
        for (slot, now) in down.into_iter().enumerate() {
            self.pressed[slot] = now && !self.down[slot];
            self.repeated[slot] = self.pressed[slot];
            if self.pressed[slot] {
                self.waits[slot] = FIRST_REPEAT;
            } else if now {
                self.waits[slot] -= delta;
                if self.waits[slot] <= 0.0 {
                    self.waits[slot] = NEXT_REPEAT;
                    self.repeated[slot] = true;
                }
            }
        }
        self.down = down;
        self.stick = round_zone(raw.left);
        let [x, y] = round_zone(raw.right);
        let speed = x.hypot(y).powf(LOOK_STEEPNESS) * LOOK_SPEED * delta;
        self.look = [x * speed, -y * speed];
    }
}

pub(crate) struct Pads {
    source: Option<Gilrs>,
    active: Option<GamepadId>,
}

impl Pads {
    pub fn new() -> Self {
        Self {
            source: Gilrs::new().ok(),
            active: None,
        }
    }

    pub fn read(&mut self) -> Option<Raw> {
        let source = self.source.as_mut()?;
        while let Some(event) = source.next_event() {
            self.active = Some(event.id);
        }
        let pad = self
            .active
            .and_then(|id| source.connected_gamepad(id))
            .or_else(|| source.gamepads().next().map(|(_, pad)| pad))?;
        let mut raw = Raw::default();
        for (button, slot) in PARTS {
            raw.down[slot as usize] = pad.is_pressed(button);
        }
        let axes = |x, y| [pad.value(x), pad.value(y)];
        raw.left = axes(Axis::LeftStickX, Axis::LeftStickY);
        raw.right = axes(Axis::RightStickX, Axis::RightStickY);
        raw.triggers = [gilrs::Button::LeftTrigger2, gilrs::Button::RightTrigger2]
            .map(|button| pad.button_data(button).map_or(0.0, |data| data.value()));
        Some(raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resting_stick_is_silent_and_a_full_one_reaches_one() {
        assert_eq!(round_zone([0.1, -0.09]), [0.0; 2]);
        let [x, y] = round_zone([0.6, 0.8]);
        assert!((x.hypot(y) - 1.0).abs() < 1e-3);
        assert!(round_zone([0.3, 0.0])[0] < 0.25);
    }

    #[test]
    fn a_held_direction_repeats_and_a_press_does_not() {
        let mut pad = Pad::default();
        let raw = Raw {
            left: [0.1, 0.9],
            ..Raw::default()
        };
        let (mut presses, mut repeats) = (0, 0);
        for _ in 0..60 {
            pad.update(&raw, 1.0 / 60.0);
            presses += u32::from(pad.pressed[Button::TiltUp as usize]);
            repeats += u32::from(pad.repeated[Button::TiltUp as usize]);
        }
        assert_eq!(presses, 1);
        assert!((6..=8).contains(&repeats), "{repeats}");
        assert!(!pad.down[Button::TiltRight as usize]);
    }

    #[test]
    fn looking_turns_by_time_and_not_by_frames() {
        let raw = Raw {
            right: [1.0, 0.0],
            ..Raw::default()
        };
        let turn = |frames: u32| {
            let mut pad = Pad::default();
            (0..frames)
                .map(|_| {
                    pad.update(&raw, 1.0 / frames as f32);
                    pad.look[0]
                })
                .sum::<f32>()
        };
        assert!((turn(30) - turn(144)).abs() < 1.0);
    }
}
