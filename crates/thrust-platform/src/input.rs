use crate::Button;
use crate::pad::{Pad, Raw};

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

#[derive(Default)]
pub struct Input {
    held: [bool; KEY_COUNT],
    pressed: [bool; KEY_COUNT],
    pad: Pad,
    pad_held: [bool; KEY_COUNT],
    pub look: [f32; 2],
    pub cursor: [f32; 2],
    pub scroll: f32,
    pub captured: bool,
}

impl Input {
    pub fn held(&self, key: Key) -> bool {
        self.held[key as usize] || self.pad_held[key as usize]
    }

    pub fn pressed(&self, key: Key) -> bool {
        self.pressed[key as usize]
    }

    pub fn axis(&self, negative: Key, positive: Key) -> f32 {
        f32::from(u8::from(self.held(positive))) - f32::from(u8::from(self.held(negative)))
    }

    pub fn travel(&self) -> [f32; 2] {
        let [x, y] = self.pad.stick;
        let x = x + self.axis(Key::Left, Key::Right);
        let y = y + self.axis(Key::Back, Key::Forward);
        let length = x.hypot(y).max(1.0);
        [x / length, y / length]
    }

    pub fn button(&self, button: Button) -> bool {
        self.pad.down[button as usize]
    }

    pub(crate) fn play(&mut self, raw: &Raw, buttons: &[(Button, Key)], delta: f32) {
        self.pad.update(raw, delta);
        self.pad_held = [false; KEY_COUNT];
        for (button, key) in buttons {
            let (button, slot) = (*button as usize, *key as usize);
            let steps = matches!(key, Key::MenuUp | Key::MenuDown | Key::MenuLeft | Key::MenuRight);
            self.pad_held[slot] |= self.pad.down[button];
            self.pressed[slot] |= if steps {
                self.pad.repeated[button]
            } else {
                self.pad.pressed[button]
            };
        }
        self.look[0] += self.pad.look[0];
        self.look[1] += self.pad.look[1];
    }

    pub(crate) fn set(&mut self, key: Key, down: bool) {
        let slot = key as usize;
        self.pressed[slot] |= down && !self.held[slot];
        self.held[slot] = down;
    }

    pub(crate) fn end_frame(&mut self) {
        self.pressed = [false; KEY_COUNT];
        self.look = [0.0; 2];
        self.scroll = 0.0;
    }

    pub(crate) fn release_all(&mut self) {
        self.held = [false; KEY_COUNT];
        self.pad = Pad::default();
        self.pad_held = [false; KEY_COUNT];
        self.end_frame();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_held_while_the_layout_changes_is_not_a_new_press() {
        let mut input = Input::default();
        let mut raw = Raw::default();
        raw.down[Button::South as usize] = true;
        input.play(&raw, &[(Button::South, Key::Accept)], 0.01);
        assert!(input.pressed(Key::Accept));
        input.end_frame();
        input.play(&raw, &[(Button::South, Key::Up)], 0.01);
        assert!(!input.pressed(Key::Up) && input.held(Key::Up) && !input.held(Key::Accept));
    }

    #[test]
    fn stick_and_keys_together_are_not_faster() {
        let mut input = Input::default();
        input.set(Key::Forward, true);
        input.play(
            &Raw {
                left: [0.5, 0.8],
                ..Raw::default()
            },
            &[],
            0.01,
        );
        let [x, y] = input.travel();
        assert!((x.hypot(y) - 1.0).abs() < 1e-5 && y > x);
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
}
