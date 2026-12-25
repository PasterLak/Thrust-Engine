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
    L,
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
const MOST_STROKES: usize = 32;
const MOST_TYPED: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Modifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Stroke {
    pub key: Key,
    pub modifiers: Modifiers,
}

pub struct Input {
    held: [bool; KEY_COUNT],
    pressed: [bool; KEY_COUNT],
    pub look: [f32; 2],
    pub cursor: [f32; 2],
    pub scroll: f32,
    pub captured: bool,
    typed: String,
    strokes: Vec<Stroke>,
}

impl Default for Input {
    fn default() -> Self {
        Self {
            held: [false; KEY_COUNT],
            pressed: [false; KEY_COUNT],
            look: [0.0; 2],
            cursor: [0.0; 2],
            scroll: 0.0,
            captured: false,
            typed: String::with_capacity(MOST_TYPED),
            strokes: Vec::with_capacity(MOST_STROKES),
        }
    }
}

impl Input {
    pub fn held(&self, key: Key) -> bool {
        self.held[key as usize]
    }

    pub fn pressed(&self, key: Key) -> bool {
        self.pressed[key as usize]
    }

    pub fn axis(&self, negative: Key, positive: Key) -> f32 {
        f32::from(u8::from(self.held(positive))) - f32::from(u8::from(self.held(negative)))
    }

    pub fn typed(&self) -> &str {
        &self.typed
    }

    pub fn strokes(&self) -> &[Stroke] {
        &self.strokes
    }

    pub fn modifiers(&self) -> Modifiers {
        let either = |keys: [Key; 2]| keys.into_iter().any(|key| self.held(key));
        Modifiers {
            shift: either([Key::Sprint, Key::RightShift]),
            control: either([Key::Crouch, Key::RightControl]),
            alt: either([Key::LeftAlt, Key::RightAlt]),
        }
    }

    pub fn strike(&mut self, key: Key) {
        if self.strokes.len() < MOST_STROKES {
            let modifiers = self.modifiers();
            self.strokes.push(Stroke { key, modifiers });
        }
    }

    pub fn write(&mut self, text: &str) {
        let shown = text.chars().filter(|letter| !letter.is_control());
        for letter in shown {
            if self.typed.len() + letter.len_utf8() <= MOST_TYPED {
                self.typed.push(letter);
            }
        }
    }

    pub fn set(&mut self, key: Key, down: bool) {
        let slot = key as usize;
        self.pressed[slot] |= down && !self.held[slot];
        self.held[slot] = down;
    }

    pub fn end_frame(&mut self) {
        self.pressed = [false; KEY_COUNT];
        self.look = [0.0; 2];
        self.scroll = 0.0;
        self.typed.clear();
        self.strokes.clear();
    }

    pub(crate) fn release_all(&mut self) {
        self.held = [false; KEY_COUNT];
        self.end_frame();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn strokes_and_text_last_one_frame_and_stay_within_their_limits() {
        let mut input = Input::default();
        input.set(Key::RightShift, true);
        input.set(Key::B, true);
        input.strike(Key::B);
        input.write("B\u{8}\r");
        let stroke = input.strokes()[0];
        assert!(stroke.key == Key::B && stroke.modifiers.shift && !stroke.modifiers.control);
        assert_eq!(input.typed(), "B");
        for _ in 0..1000 {
            input.strike(Key::B);
            input.write("\u{416}");
        }
        assert_eq!(input.strokes().len(), MOST_STROKES);
        assert!(input.typed().len() <= MOST_TYPED);
        input.end_frame();
        assert!(input.typed().is_empty() && input.strokes().is_empty());
        assert!(input.held(Key::B));
    }
}
