use winit::event::{ElementState, KeyEvent, Modifiers as WindowModifiers};
use winit::keyboard::{KeyCode, PhysicalKey};

pub(crate) const MOST_TYPED: usize = 64;
const MAC: bool = cfg!(any(target_os = "macos", target_os = "ios"));

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Modifiers {
    pub control: bool,
    pub shift: bool,
    pub alt: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Typed {
    Text(char),
    Shortcut(char),
    Enter,
    Escape,
    Backspace,
    Delete,
    Tab,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Function(u8),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Stroke {
    pub typed: Typed,
    pub modifiers: Modifiers,
}

impl From<&WindowModifiers> for Modifiers {
    fn from(modifiers: &WindowModifiers) -> Self {
        let state = modifiers.state();
        Self {
            control: state.control_key() || MAC && state.super_key(),
            shift: state.shift_key(),
            alt: state.alt_key(),
        }
    }
}

fn special(code: KeyCode) -> Option<Typed> {
    Some(match code {
        KeyCode::Enter | KeyCode::NumpadEnter => Typed::Enter,
        KeyCode::Escape => Typed::Escape,
        KeyCode::Backspace => Typed::Backspace,
        KeyCode::Delete => Typed::Delete,
        KeyCode::Tab => Typed::Tab,
        KeyCode::ArrowLeft => Typed::Left,
        KeyCode::ArrowRight => Typed::Right,
        KeyCode::ArrowUp => Typed::Up,
        KeyCode::ArrowDown => Typed::Down,
        KeyCode::Home => Typed::Home,
        KeyCode::End => Typed::End,
        KeyCode::PageUp => Typed::PageUp,
        KeyCode::PageDown => Typed::PageDown,
        KeyCode::F1 => Typed::Function(1),
        KeyCode::F2 => Typed::Function(2),
        KeyCode::F3 => Typed::Function(3),
        KeyCode::F4 => Typed::Function(4),
        KeyCode::F5 => Typed::Function(5),
        KeyCode::F6 => Typed::Function(6),
        KeyCode::F7 => Typed::Function(7),
        KeyCode::F8 => Typed::Function(8),
        KeyCode::F9 => Typed::Function(9),
        KeyCode::F10 => Typed::Function(10),
        KeyCode::F11 => Typed::Function(11),
        KeyCode::F12 => Typed::Function(12),
        _ => return None,
    })
}

fn letter(code: KeyCode) -> Option<char> {
    const LETTERS: [KeyCode; 26] = [
        KeyCode::KeyA,
        KeyCode::KeyB,
        KeyCode::KeyC,
        KeyCode::KeyD,
        KeyCode::KeyE,
        KeyCode::KeyF,
        KeyCode::KeyG,
        KeyCode::KeyH,
        KeyCode::KeyI,
        KeyCode::KeyJ,
        KeyCode::KeyK,
        KeyCode::KeyL,
        KeyCode::KeyM,
        KeyCode::KeyN,
        KeyCode::KeyO,
        KeyCode::KeyP,
        KeyCode::KeyQ,
        KeyCode::KeyR,
        KeyCode::KeyS,
        KeyCode::KeyT,
        KeyCode::KeyU,
        KeyCode::KeyV,
        KeyCode::KeyW,
        KeyCode::KeyX,
        KeyCode::KeyY,
        KeyCode::KeyZ,
    ];
    let index = LETTERS.iter().position(|key| *key == code)?;
    Some(char::from(b'a' + index as u8))
}

pub(crate) fn strokes(event: &KeyEvent, modifiers: Modifiers, mut put: impl FnMut(Stroke)) {
    if event.state != ElementState::Pressed {
        return;
    }
    let code = match event.physical_key {
        PhysicalKey::Code(code) => Some(code),
        PhysicalKey::Unidentified(_) => None,
    };
    translate(code, event.text.as_deref(), modifiers, MAC, |typed| {
        put(Stroke { typed, modifiers });
    });
}

fn translate(
    code: Option<KeyCode>,
    text: Option<&str>,
    modifiers: Modifiers,
    mac: bool,
    mut put: impl FnMut(Typed),
) {
    if let Some(typed) = code.and_then(special) {
        put(typed);
        return;
    }
    let shortcut = if mac {
        modifiers.control
    } else {
        modifiers.control != modifiers.alt
    };
    if shortcut {
        if let Some(letter) = code.and_then(letter) {
            put(Typed::Shortcut(letter));
        }
        return;
    }
    for letter in text.unwrap_or("").chars().filter(|letter| !letter.is_control()) {
        put(Typed::Text(letter));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed_on(mac: bool, code: KeyCode, text: &str, modifiers: Modifiers) -> Vec<Typed> {
        let mut output = Vec::new();
        translate(Some(code), Some(text), modifiers, mac, |typed| output.push(typed));
        output
    }

    fn typed(code: KeyCode, text: &str, modifiers: Modifiers) -> Vec<Typed> {
        typed_on(false, code, text, modifiers)
    }

    #[test]
    fn option_writes_letters_on_a_mac() {
        let option = Modifiers {
            alt: true,
            ..Modifiers::default()
        };
        let both = Modifiers {
            control: true,
            ..option
        };
        assert_eq!(typed_on(true, KeyCode::KeyL, "@", option), [Typed::Text('@')]);
        assert_eq!(typed_on(true, KeyCode::KeyL, "@", both), [Typed::Shortcut('l')]);
        assert_eq!(typed(KeyCode::KeyL, "l", option), [Typed::Shortcut('l')]);
    }

    #[test]
    fn shortcuts_follow_the_place_of_a_key_and_text_the_layout() {
        let plain = Modifiers::default();
        let control = Modifiers {
            control: true,
            ..plain
        };
        assert_eq!(typed(KeyCode::KeyC, "с", plain), [Typed::Text('с')]);
        assert_eq!(typed(KeyCode::KeyC, "с", control), [Typed::Shortcut('c')]);
        assert_eq!(typed(KeyCode::Enter, "\r", plain), [Typed::Enter]);
        assert_eq!(typed(KeyCode::Digit1, "\u{1}", control), []);
        let graphic = Modifiers { alt: true, ..control };
        assert_eq!(typed(KeyCode::KeyQ, "@", graphic), [Typed::Text('@')]);
    }
}
