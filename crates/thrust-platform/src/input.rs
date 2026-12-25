
use crate::keyboard::{COUNT, KeyButton};
use crate::layout::{Layout, Repeats, turning};
use crate::typing::MOST_TYPED;
use crate::{GAMEPADS, Gamepad, GamepadState};
use crate::{Modifiers, Stroke, Touch};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(usize)]
pub enum Key {
    Forward,
    Back,
    Left,
    Right,
    Up,
    Down,
    Sprint,
    Fly,
    Preset1,
    Preset2,
    Preset3,
    Preset4,
    Preset5,
    Preset6,
    Weather,
    Sound,
    Debug,
    Fullscreen,
    Escape,
    MenuUp,
    MenuDown,
    MenuLeft,
    MenuRight,
    Accept,
    Click,
    SecondClick,
    Interact,
    Crouch,
    Photo,
    Capture,
    Light,
}

const KEY_COUNT: usize = Key::Light as usize + 1;

struct Held([bool; COUNT]);

impl Default for Held {
    fn default() -> Self {
        Self([false; COUNT])
    }
}

#[derive(Default)]
pub struct Input {
    held: [bool; KEY_COUNT],
    pressed: [bool; KEY_COUNT],
    buttons_held: Held,
    buttons_pressed: Held,
    gamepads: [Option<Gamepad>; GAMEPADS],
    gamepad_last: bool,
    button_held: [bool; KEY_COUNT],
    repeats: Repeats,
    pub look: [f32; 2],
    pub cursor: [f32; 2],
    pub scroll: f32,
    pub captured: bool,
    pub modifiers: Modifiers,
    pub typed: Vec<Stroke>,
    pub touches: Vec<Touch>,
    pub(crate) pointer: Option<u64>,
}

impl Input {
    pub fn button_held(&self, button: KeyButton) -> bool {
        self.buttons_held.0[button.index()]
    }

    pub fn button_pressed(&self, button: KeyButton) -> bool {
        self.buttons_pressed.0[button.index()]
    }

    pub fn held(&self, key: Key) -> bool {
        self.held[key as usize] || self.button_held[key as usize]
    }

    pub fn pressed(&self, key: Key) -> bool {
        self.pressed[key as usize]
    }

    pub fn axis(&self, negative: Key, positive: Key) -> f32 {
        f32::from(u8::from(self.held(positive))) - f32::from(u8::from(self.held(negative)))
    }

    pub fn set(&mut self, key: Key, down: bool) {
        let slot = key as usize;
        self.pressed[slot] |= down && !self.held[slot];
        self.held[slot] = down;
        self.gamepad_last &= !down;
    }

    pub fn gamepad(&self, slot: usize) -> Option<&Gamepad> {
        self.gamepads.get(slot)?.as_ref()
    }

    pub fn any_gamepad(&self) -> Gamepad {
        let mut joined = Gamepad::default();
        for gamepad in self.gamepads.iter().flatten() {
            joined.join(gamepad);
        }
        joined
    }

    pub fn uses_gamepad(&self) -> bool {
        self.gamepad_last && self.gamepads.iter().any(Option::is_some)
    }

    pub fn set_button(&mut self, button: KeyButton, down: bool) {
        let slot = button.index();
        self.buttons_pressed.0[slot] |= down && !self.buttons_held.0[slot];
        self.buttons_held.0[slot] = down;
    }

    pub fn set_gamepad(&mut self, slot: usize, state: Option<GamepadState>) {
        let Some(place) = self.gamepads.get_mut(slot) else {
            return;
        };
        let Some(state) = state else {
            *place = None;
            return;
        };
        let connected = place.is_none();
        let gamepad = place.get_or_insert_default();
        gamepad.update(state);
        self.gamepad_last |= connected || gamepad.active();
    }

    pub fn play(&mut self, layout: &Layout, delta: f32) {
        self.button_held = [false; KEY_COUNT];
        if layout.is_empty() {
            return;
        }
        let pad = self.any_gamepad();
        for (button, key) in layout {
            self.button_held[*key as usize] |= pad.held(*button);
            self.pressed[*key as usize] |= pad.pressed(*button);
        }
        for key in self.repeats.due(&pad, layout, delta).into_iter().flatten() {
            self.pressed[key as usize] = true;
        }
        let [x, y] = turning(&pad, delta);
        self.look[0] += x;
        self.look[1] += y;
    }

    pub fn end_frame(&mut self) {
        self.buttons_pressed = Held::default();
        self.typed.clear();
        self.pressed = [false; KEY_COUNT];
        self.gamepads.iter_mut().flatten().for_each(Gamepad::end_frame);
        self.look = [0.0; 2];
        self.scroll = 0.0;
        self.typed.clear();
        self.end_touches();
    }

    pub(crate) fn stroke(&mut self, stroke: Stroke) {
        if self.typed.len() < MOST_TYPED {
            self.typed.push(stroke);
        }
    }

    pub(crate) fn mute_gamepad(&mut self, slot: usize, state: Option<GamepadState>) {
        if let Some(place) = self.gamepads.get_mut(slot) {
            *place = state.map(|state| {
                let mut gamepad = Gamepad::default();
                gamepad.mute(state);
                gamepad
            });
        }
    }

    pub(crate) fn release_all(&mut self) {
        self.held = [false; KEY_COUNT];
        self.buttons_held = Held::default();
        self.button_held = [false; KEY_COUNT];
        self.modifiers = Modifiers::default();
        self.touches.clear();
        self.pointer = None;
        for gamepad in self.gamepads.iter_mut().flatten() {
            *gamepad = Gamepad::default();
        }
        self.end_frame();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Button;

    #[test]
    fn press_is_reported_once_and_hold_persists() {
        let mut input = Input::default();
        input.set(Key::Up, true);
        assert!(input.pressed(Key::Up) && input.held(Key::Up));
        input.end_frame();
        input.set(Key::Up, true);
        assert!(!input.pressed(Key::Up) && input.held(Key::Up));
        input.release_all();
        assert!(!input.held(Key::Up));
    }

    #[test]
    fn gamepads_are_joined_and_leave() {
        let mut input = Input::default();
        let mut steer = GamepadState::default();
        steer.left = [-1.0, 0.0];
        input.set_gamepad(0, Some(steer));
        input.set_gamepad(2, Some(GamepadState::default().with(Button::South)));
        let all = input.any_gamepad();
        assert!(all.pressed(Button::South) && all.left() == [-1.0, 0.0]);
        input.end_frame();
        let all = input.any_gamepad();
        assert!(!all.pressed(Button::South) && all.held(Button::South));
        input.set_gamepad(0, None);
        assert!(input.gamepad(0).is_none() && input.any_gamepad().left() == [0.0; 2]);
    }

    #[test]
    fn the_last_used_device_is_known() {
        let mut input = Input::default();
        assert!(!input.uses_gamepad());
        input.set_gamepad(0, Some(GamepadState::default()));
        assert!(input.uses_gamepad());
        input.set(Key::Up, true);
        input.set_gamepad(0, Some(GamepadState::default()));
        assert!(!input.uses_gamepad());
        input.set_gamepad(0, Some(GamepadState::default().with(Button::Start)));
        assert!(input.uses_gamepad());
        input.set_gamepad(0, None);
        assert!(!input.uses_gamepad());
    }

    #[test]
    fn any_key_works_by_its_name() {
        let mut input = Input::default();
        let button = KeyButton::named("T").unwrap();
        input.set_button(button, true);
        assert!(input.button_pressed(button) && input.button_held(button));
        input.end_frame();
        assert!(!input.button_pressed(button) && input.button_held(button));
        input.release_all();
        assert!(!input.button_held(button));
    }

}
