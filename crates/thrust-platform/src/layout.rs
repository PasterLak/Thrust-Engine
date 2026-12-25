use crate::{Button, Gamepad, Input, Key};

pub type Layout = [(Button, Key)];

pub const DEFAULT_BUTTONS: &Layout = &[
    (Button::South, Key::Up),
    (Button::East, Key::Crouch),
    (Button::West, Key::Interact),
    (Button::LeftStick, Key::Sprint),
    (Button::RightTrigger, Key::Click),
    (Button::LeftTrigger, Key::SecondClick),
    (Button::Start, Key::Escape),
];

pub const MENU_BUTTONS: &Layout = &[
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

const STEPS: [Key; 4] = [Key::MenuUp, Key::MenuDown, Key::MenuLeft, Key::MenuRight];
const FIRST_REPEAT: f32 = 0.4;
const NEXT_REPEAT: f32 = 0.09;
const LOOK_SPEED: f32 = 1500.0;
const LOOK_STEEPNESS: f32 = 0.65;

#[derive(Default)]
pub(crate) struct Repeats([f32; STEPS.len()]);

impl Repeats {
    pub(crate) fn due(&mut self, pad: &Gamepad, layout: &Layout, delta: f32) -> [Option<Key>; STEPS.len()] {
        let mut due = [None; STEPS.len()];
        for ((wait, key), due) in self.0.iter_mut().zip(STEPS).zip(&mut due) {
            let mut buttons = layout.iter().filter(|(_, target)| *target == key);
            if buttons.clone().any(|(button, _)| pad.pressed(*button)) {
                *wait = FIRST_REPEAT;
            } else if buttons.any(|(button, _)| pad.held(*button)) {
                *wait -= delta;
                if *wait <= 0.0 {
                    *wait = NEXT_REPEAT;
                    *due = Some(key);
                }
            } else {
                *wait = FIRST_REPEAT;
            }
        }
        due
    }
}

pub(crate) fn turning(pad: &Gamepad, delta: f32) -> [f32; 2] {
    let [x, y] = pad.right();
    let speed = x.hypot(y).powf(LOOK_STEEPNESS) * LOOK_SPEED * delta;
    [x * speed, -y * speed]
}

impl Input {
    pub fn travel(&self) -> [f32; 2] {
        let [x, y] = self.any_gamepad().left();
        let x = x + self.axis(Key::Left, Key::Right);
        let y = y + self.axis(Key::Back, Key::Forward);
        let length = x.hypot(y).max(1.0);
        [x / length, y / length]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GamepadState;

    fn state(left: [f32; 2], right: [f32; 2]) -> Option<GamepadState> {
        let mut state = GamepadState::default();
        (state.left, state.right) = (left, right);
        Some(state)
    }

    #[test]
    fn a_button_held_while_the_layout_changes_is_not_a_new_press() {
        let mut input = Input::default();
        let south = Some(GamepadState::default().with(Button::South));
        input.set_gamepad(0, south);
        input.play(&[(Button::South, Key::Accept)], 0.01);
        assert!(input.pressed(Key::Accept));
        input.end_frame();
        input.set_gamepad(0, south);
        input.play(&[(Button::South, Key::Up)], 0.01);
        assert!(!input.pressed(Key::Up) && input.held(Key::Up) && !input.held(Key::Accept));
    }

    #[test]
    fn stick_and_keys_together_are_not_faster() {
        let mut input = Input::default();
        input.set(Key::Forward, true);
        input.set_gamepad(0, state([0.5, 0.8], [0.0; 2]));
        let [x, y] = input.travel();
        assert!((x.hypot(y) - 1.0).abs() < 1e-5 && y > x);
    }

    #[test]
    fn a_held_menu_direction_repeats() {
        let mut input = Input::default();
        let mut steps = 0;
        for _ in 0..60 {
            input.set_gamepad(0, state([0.1, 0.9], [0.0; 2]));
            input.play(MENU_BUTTONS, 1.0 / 60.0);
            steps += u32::from(input.pressed(Key::MenuUp));
            assert!(!input.held(Key::MenuRight));
            input.end_frame();
        }
        assert!((6..=8).contains(&steps), "{steps}");
    }

    #[test]
    fn looking_turns_by_time_and_only_with_a_layout() {
        let turn = |frames: u32, layout: &Layout| {
            let mut input = Input::default();
            (0..frames)
                .map(|_| {
                    input.set_gamepad(0, state([0.0; 2], [1.0, 0.0]));
                    input.play(layout, 1.0 / frames as f32);
                    let turned = input.look[0];
                    input.end_frame();
                    turned
                })
                .sum::<f32>()
        };
        assert!((turn(30, DEFAULT_BUTTONS) - turn(144, DEFAULT_BUTTONS)).abs() < 1.0);
        assert_eq!(turn(30, &[]), 0.0);
    }
}
