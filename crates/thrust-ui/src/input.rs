#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edit {
    Write(char),
    Move(Step),
    Select(Step),
    All,
    Erase,
    Delete,
    Copy,
    Cut,
    Undo,
    Redo,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Left,
    Right,
    WordLeft,
    WordRight,
    Home,
    End,
    Up,
    Down,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Finger {
    pub start: [f32; 2],
    pub place: [f32; 2],
}

#[derive(Clone, Default, Debug)]
pub struct UiInput {
    pub pointer: Option<[f32; 2]>,
    pub down: bool,
    pub second: bool,
    pub finger: bool,
    pub rested: [f32; 2],
    pub short: bool,
    pub shift: bool,
    pub fingers: Vec<Finger>,
    pub shortcuts: Vec<char>,
    pub scroll: f32,
    pub tab: i32,
    pub step: [i32; 2],
    pub accept: bool,
    pub back: bool,
    pub delta: f32,
    pub edits: Vec<Edit>,
    pub pasted: String,
    pub composing: String,
}

#[cfg(feature = "window")]
impl Edit {
    pub fn read(stroke: &thrust_platform::Stroke, edits: &mut Vec<Self>) -> bool {
        use thrust_platform::Typed;
        let word = stroke.modifiers.control || stroke.modifiers.alt;
        let go = |near: Step, far: Step| {
            let step = if word { far } else { near };
            if stroke.modifiers.shift {
                Self::Select(step)
            } else {
                Self::Move(step)
            }
        };
        let edit = match stroke.typed {
            Typed::Text(letter) => Self::Write(letter),
            Typed::Left => go(Step::Left, Step::WordLeft),
            Typed::Right => go(Step::Right, Step::WordRight),
            Typed::Up => go(Step::Up, Step::Up),
            Typed::Down => go(Step::Down, Step::Down),
            Typed::Home => go(Step::Home, Step::Home),
            Typed::End => go(Step::End, Step::End),
            Typed::Backspace => {
                edits.extend(word.then_some(Self::Select(Step::WordLeft)));
                Self::Erase
            }
            Typed::Delete => {
                edits.extend(word.then_some(Self::Select(Step::WordRight)));
                Self::Delete
            }
            Typed::Shortcut('z') if stroke.modifiers.shift => Self::Redo,
            Typed::Shortcut('z') => Self::Undo,
            Typed::Shortcut('y') => Self::Redo,
            Typed::Shortcut('a') => Self::All,
            Typed::Shortcut('c') => Self::Copy,
            Typed::Shortcut('x') => Self::Cut,
            _ => return false,
        };
        edits.push(edit);
        true
    }
}

#[cfg(feature = "window")]
impl UiInput {
    pub fn read(&mut self, input: &thrust_platform::Input, size: [f32; 2], delta: f32) {
        use thrust_platform::{Key, Typed};
        self.edits.clear();
        self.pasted.clear();
        self.composing.clear();
        self.composing.push_str(input.composing());
        self.step = [0; 2];
        self.delta = delta;
        self.tab = 0;
        let moved = std::mem::replace(&mut self.rested, input.cursor) != input.cursor;
        let touched = !input.touches.is_empty();
        let short = std::mem::take(&mut self.short);
        let lifted = self.finger && !touched && !moved && !short && !input.pressed(Key::Click);
        self.finger = touched || lifted || self.finger && short;
        self.short = input.pressed(Key::Click) && !input.held(Key::Click);
        self.down = input.held(Key::Click) || self.short;
        self.shift = input.held_modifiers().shift;
        self.shortcuts.clear();
        self.fingers.clear();
        let there = |[x, y]: [f32; 2]| [x * size[0], y * size[1]];
        let held = input.touches.iter().filter(|touch| !touch.ended);
        self.fingers.extend(held.map(|touch| Finger {
            start: there(touch.start),
            place: there(touch.place),
        }));
        let place = [input.cursor[0] * size[0], input.cursor[1] * size[1]];
        self.pointer = (!input.captured && !lifted).then_some(place);
        self.second = input.held(Key::SecondClick) || input.pressed(Key::SecondClick);
        self.scroll = input.scroll;
        self.accept = input.pressed(Key::Accept);
        self.back = input.pressed(Key::Escape);
        for stroke in &input.typed {
            if let Typed::Shortcut(letter) = stroke.typed {
                self.shortcuts.push(letter);
            }
            match stroke.typed {
                Typed::Shortcut('v') => {
                    self.pasted = thrust_platform::clipboard().unwrap_or_default();
                }
                Typed::Tab => self.tab = if stroke.modifiers.shift { -1 } else { 1 },
                Typed::Up => self.step[1] = -1,
                Typed::Down => self.step[1] = 1,
                _ => {}
            }
            if !stroke.modifiers.shift && !stroke.modifiers.control && !stroke.modifiers.alt {
                match stroke.typed {
                    Typed::Left => self.step[0] = -1,
                    Typed::Right => self.step[0] = 1,
                    _ => {}
                }
            }
            Edit::read(stroke, &mut self.edits);
        }
        for (key, axis, way) in [
            (Key::MenuLeft, 0, -1),
            (Key::MenuRight, 0, 1),
            (Key::MenuUp, 1, -1),
            (Key::MenuDown, 1, 1),
        ] {
            if input.pressed(key) {
                self.step[axis] = way;
            }
        }
    }
}

#[cfg(all(test, feature = "window"))]
mod tests {
    use super::*;
    use thrust_platform::{Input, Key, Modifiers, Stroke, Typed};

    #[test]
    fn a_frame_of_the_window_becomes_input() {
        let mut window = Input::default();
        window.set(Key::Click, true);
        window.set(Key::Accept, true);
        window.set(Key::MenuDown, true);
        window.cursor = [0.25, 0.5];
        for typed in [Typed::Text('ж'), Typed::Backspace, Typed::Enter] {
            window.typed.push(Stroke {
                typed,
                modifiers: Modifiers::default(),
            });
        }
        let mut input = UiInput::default();
        input.read(&window, [400.0, 200.0], 0.1);
        assert!(input.down && input.accept && !input.back);
        assert_eq!((input.pointer, input.step), (Some([100.0, 100.0]), [0, 1]));
        assert_eq!(input.edits, [Edit::Write('ж'), Edit::Erase]);
        window.end_frame();
        let modifiers = Modifiers {
            control: true,
            shift: true,
            alt: false,
        };
        for typed in [Typed::Left, Typed::Backspace, Typed::Shortcut('x')] {
            window.typed.push(Stroke { typed, modifiers });
        }
        input.read(&window, [400.0, 200.0], 0.1);
        let word = Edit::Select(Step::WordLeft);
        assert_eq!(input.edits, [word, word, Edit::Erase, Edit::Cut]);
        window.captured = true;
        window.end_frame();
        input.read(&window, [400.0, 200.0], 0.1);
        assert!(input.down && !input.accept && input.pointer.is_none() && input.edits.is_empty());
    }
}
