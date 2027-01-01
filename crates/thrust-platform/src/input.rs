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
    TurnLeft,
    PageUp,
    PageDown,
    MiddleClick,
    RightShift,
    RightControl,
    LeftAlt,
    RightAlt,
    Digit0,
    Digit7,
    Digit8,
    Digit9,
    B,
    G,
    H,
    I,
    J,
    K,
    N,
    O,
    T,
    U,
    V,
    X,
    Y,
    Z,
    Comma,
    Period,
    Slash,
    Semicolon,
    Quote,
    Minus,
    Equal,
    LeftBracket,
    RightBracket,
    Backslash,
    Backquote,
    Tab,
    Backspace,
    Delete,
    Insert,
    Home,
    End,
    PadEnter,
    PadAdd,
    PadSubtract,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    Pause,
}

const KEY_COUNT: usize = Key::Pause as usize + 1;
const MOST_PRESSES: usize = 32;
pub(crate) const MOST_TEXT: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Press {
    pub key: Key,
    pub modifiers: Modifiers,
}

pub struct Input {
    held: [bool; KEY_COUNT],
    pressed: [bool; KEY_COUNT],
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
    text: String,
    pub(crate) composing: String,
    presses: Vec<Press>,
    pub touches: Vec<Touch>,
    pub(crate) pointer: Option<u64>,
}

impl Default for Input {
    fn default() -> Self {
        Self {
            held: [false; KEY_COUNT],
            pressed: [false; KEY_COUNT],
            gamepads: Default::default(),
            gamepad_last: false,
            button_held: [false; KEY_COUNT],
            repeats: Repeats::default(),
            look: [0.0; 2],
            cursor: [0.0; 2],
            scroll: 0.0,
            captured: false,
            modifiers: Modifiers::default(),
            typed: Vec::new(),
            text: String::with_capacity(MOST_TEXT),
            composing: String::new(),
            presses: Vec::with_capacity(MOST_PRESSES),
            touches: Vec::new(),
            pointer: None,
        }
    }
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

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn presses(&self) -> &[Press] {
        &self.presses
    }

    pub fn held_modifiers(&self) -> Modifiers {
        let either = |keys: [Key; 2]| keys.into_iter().any(|key| self.held(key));
        Modifiers {
            shift: either([Key::Sprint, Key::RightShift]),
            control: either([Key::Crouch, Key::RightControl]),
            alt: either([Key::LeftAlt, Key::RightAlt]),
        }
    }

    pub fn strike(&mut self, key: Key) {
        if self.presses.len() < MOST_PRESSES {
            let modifiers = self.held_modifiers();
            self.presses.push(Press { key, modifiers });
        }
    }

    pub fn write(&mut self, text: &str) {
        let shown = text.chars().filter(|letter| !letter.is_control());
        for letter in shown {
            if self.text.len() + letter.len_utf8() <= MOST_TEXT {
                self.text.push(letter);
            }
        }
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
        self.pressed = [false; KEY_COUNT];
        self.gamepads.iter_mut().flatten().for_each(Gamepad::end_frame);
        self.look = [0.0; 2];
        self.scroll = 0.0;
        self.typed.clear();
        self.text.clear();
        self.presses.clear();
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
                let mut gamepad = place.unwrap_or_default();
                gamepad.mute(state);
                gamepad
            });
        }
    }

    pub(crate) fn release_all(&mut self) {
        self.held = [false; KEY_COUNT];
        self.button_held = [false; KEY_COUNT];
        self.modifiers = Modifiers::default();
        self.composing.clear();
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
    fn presses_and_text_last_one_frame_and_stay_within_their_limits() {
        let mut input = Input::default();
        input.set(Key::RightShift, true);
        input.set(Key::B, true);
        input.strike(Key::B);
        input.write("B\u{8}\r");
        let press = input.presses()[0];
        assert!(press.key == Key::B && press.modifiers.shift && !press.modifiers.control);
        assert_eq!(input.text(), "B");
        for _ in 0..1000 {
            input.strike(Key::B);
            input.write("\u{416}");
        }
        assert_eq!(input.presses().len(), MOST_PRESSES);
        assert!(input.text().len() <= MOST_TEXT);
        input.end_frame();
        assert!(input.text().is_empty() && input.presses().is_empty());
        assert!(input.held(Key::B));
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
