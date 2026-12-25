use crate::layout::{Layout, Repeats, turning};
use crate::typing::MOST_TYPED;
use crate::{GAMEPADS, Gamepad, GamepadState};
use crate::{Modifiers, Stroke, Touch};
use std::ops::{Index, IndexMut};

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
    Extra,
    MiddleClick,
}

const KEY_COUNT: usize = Key::MiddleClick as usize + 1;

#[derive(Clone, Copy)]
struct Keys([bool; KEY_COUNT]);

impl Default for Keys {
    fn default() -> Self {
        Self([false; KEY_COUNT])
    }
}

impl Index<usize> for Keys {
    type Output = bool;

    fn index(&self, slot: usize) -> &bool {
        &self.0[slot]
    }
}

impl IndexMut<usize> for Keys {
    fn index_mut(&mut self, slot: usize) -> &mut bool {
        &mut self.0[slot]
    }
}

#[derive(Default)]
pub struct Input {
    held: Keys,
    pressed: Keys,
    gamepads: [Option<Gamepad>; GAMEPADS],
    gamepad_last: bool,
    button_held: Keys,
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
        self.button_held = Keys::default();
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
        self.pressed = Keys::default();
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
        self.held = Keys::default();
        self.button_held = Keys::default();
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
    fn every_key_has_its_own_slot() {
        let mut input = Input::default();
        input.set(Key::MiddleClick, true);
        assert!(input.held(Key::MiddleClick) && input.pressed(Key::MiddleClick));
        assert!(!input.held(Key::Extra) && !input.held(Key::Light));
        input.end_frame();
        input.set(Key::Extra, true);
        assert!(input.pressed(Key::Extra) && !input.pressed(Key::MiddleClick));
    }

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
}
