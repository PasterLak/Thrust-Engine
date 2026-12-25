use crate::{Button, Key};

pub(crate) const KEYS: &[(Key, &str)] = &[
    (Key::Forward, "W"),
    (Key::Back, "S"),
    (Key::Left, "A"),
    (Key::Right, "D"),
    (Key::Up, "Space"),
    (Key::Down, "C"),
    (Key::Sprint, "Left Shift"),
    (Key::Fly, "F"),
    (Key::Preset1, "1"),
    (Key::Preset2, "2"),
    (Key::Preset3, "3"),
    (Key::Preset4, "4"),
    (Key::Preset5, "5"),
    (Key::Preset6, "6"),
    (Key::Weather, "R"),
    (Key::Sound, "M"),
    (Key::Debug, "F1"),
    (Key::Fullscreen, "F11"),
    (Key::Escape, "Escape"),
    (Key::MenuUp, "Up"),
    (Key::MenuDown, "Down"),
    (Key::MenuLeft, "Left"),
    (Key::MenuRight, "Right"),
    (Key::Accept, "Enter"),
    (Key::Click, "Left Mouse"),
    (Key::SecondClick, "Right Mouse"),
    (Key::Interact, "E"),
    (Key::Crouch, "Left Ctrl"),
    (Key::Photo, "P"),
    (Key::Capture, "F12"),
    (Key::Light, "L"),
    (Key::TurnLeft, "Q"),
    (Key::PageUp, "Page Up"),
    (Key::PageDown, "Page Down"),
    (Key::MiddleClick, "Middle Mouse"),
    (Key::RightShift, "Right Shift"),
    (Key::RightControl, "Right Ctrl"),
    (Key::LeftAlt, "Left Alt"),
    (Key::RightAlt, "Right Alt"),
    (Key::Digit0, "0"),
    (Key::Digit7, "7"),
    (Key::Digit8, "8"),
    (Key::Digit9, "9"),
    (Key::B, "B"),
    (Key::G, "G"),
    (Key::H, "H"),
    (Key::I, "I"),
    (Key::J, "J"),
    (Key::K, "K"),
    (Key::N, "N"),
    (Key::O, "O"),
    (Key::T, "T"),
    (Key::U, "U"),
    (Key::V, "V"),
    (Key::X, "X"),
    (Key::Y, "Y"),
    (Key::Z, "Z"),
    (Key::Comma, ","),
    (Key::Period, "."),
    (Key::Slash, "/"),
    (Key::Semicolon, ";"),
    (Key::Quote, "'"),
    (Key::Minus, "-"),
    (Key::Equal, "="),
    (Key::LeftBracket, "["),
    (Key::RightBracket, "]"),
    (Key::Backslash, "\\"),
    (Key::Backquote, "`"),
    (Key::Tab, "Tab"),
    (Key::Backspace, "Backspace"),
    (Key::Delete, "Delete"),
    (Key::Insert, "Insert"),
    (Key::Home, "Home"),
    (Key::End, "End"),
    (Key::PadEnter, "Num Enter"),
    (Key::PadAdd, "Num +"),
    (Key::PadSubtract, "Num -"),
    (Key::F2, "F2"),
    (Key::F3, "F3"),
    (Key::F4, "F4"),
    (Key::F5, "F5"),
    (Key::F6, "F6"),
    (Key::F7, "F7"),
    (Key::F8, "F8"),
    (Key::F9, "F9"),
    (Key::F10, "F10"),
    (Key::Pause, "Pause"),
];

pub(crate) const BUTTONS: &[(Button, &str)] = &[
    (Button::South, "South"),
    (Button::East, "East"),
    (Button::West, "West"),
    (Button::North, "North"),
    (Button::LeftShoulder, "Left Shoulder"),
    (Button::RightShoulder, "Right Shoulder"),
    (Button::LeftTrigger, "Left Trigger"),
    (Button::RightTrigger, "Right Trigger"),
    (Button::Select, "Select"),
    (Button::Start, "Start"),
    (Button::Guide, "Guide"),
    (Button::LeftStick, "Left Stick"),
    (Button::RightStick, "Right Stick"),
    (Button::PadUp, "Pad Up"),
    (Button::PadDown, "Pad Down"),
    (Button::PadLeft, "Pad Left"),
    (Button::PadRight, "Pad Right"),
    (Button::TiltUp, "Stick Up"),
    (Button::TiltDown, "Stick Down"),
    (Button::TiltLeft, "Stick Left"),
    (Button::TiltRight, "Stick Right"),
];

impl Key {
    pub fn name(self) -> &'static str {
        let found = KEYS.iter().find(|(key, _)| *key == self);
        found.map_or("?", |(_, name)| name)
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let found = KEYS.iter().find(|(_, own)| *own == name);
        found.map(|(key, _)| *key)
    }
}

impl Button {
    pub fn name(self) -> &'static str {
        let found = BUTTONS.iter().find(|(button, _)| *button == self);
        found.map_or("?", |(_, name)| name)
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let found = BUTTONS.iter().find(|(_, own)| *own == name);
        found.map(|(button, _)| *button)
    }
}
