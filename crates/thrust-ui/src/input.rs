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
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Left,
    Right,
    WordLeft,
    WordRight,
    Home,
    End,
}

#[derive(Clone, Default, Debug)]
pub struct UiInput {
    pub pointer: Option<[f32; 2]>,
    pub down: bool,
    pub scroll: f32,
    pub step: [i32; 2],
    pub accept: bool,
    pub back: bool,
    pub delta: f32,
    pub edits: Vec<Edit>,
    pub pasted: String,
}

#[cfg(feature = "window")]
impl UiInput {
    pub fn read(&mut self, input: &thrust_platform::Input, delta: f32) {
        use thrust_platform::{Key, Typed};
        self.edits.clear();
        self.pasted.clear();
        self.step = [0; 2];
        self.delta = delta;
        self.pointer = (!input.captured).then_some(input.cursor);
        self.down = input.held(Key::Click);
        self.scroll = input.scroll;
        self.accept = input.pressed(Key::Accept);
        self.back = input.pressed(Key::Escape);
        for stroke in &input.typed {
            let word = stroke.modifiers.control || stroke.modifiers.alt;
            let go = |near: Step, far: Step| {
                let step = if word { far } else { near };
                if stroke.modifiers.shift {
                    Edit::Select(step)
                } else {
                    Edit::Move(step)
                }
            };
            let edit = match stroke.typed {
                Typed::Text(letter) => Edit::Write(letter),
                Typed::Left => go(Step::Left, Step::WordLeft),
                Typed::Right => go(Step::Right, Step::WordRight),
                Typed::Home => go(Step::Home, Step::Home),
                Typed::End => go(Step::End, Step::End),
                Typed::Backspace | Typed::Delete => {
                    let left = stroke.typed == Typed::Backspace;
                    if word {
                        let step = if left { Step::WordLeft } else { Step::WordRight };
                        self.edits.push(Edit::Select(step));
                    }
                    if left { Edit::Erase } else { Edit::Delete }
                }
                Typed::Shortcut('a') => Edit::All,
                Typed::Shortcut('c') => Edit::Copy,
                Typed::Shortcut('x') => Edit::Cut,
                Typed::Shortcut('v') => {
                    self.pasted = thrust_platform::clipboard().unwrap_or_default();
                    continue;
                }
                Typed::Up => {
                    self.step[1] = -1;
                    continue;
                }
                Typed::Down => {
                    self.step[1] = 1;
                    continue;
                }
                _ => continue,
            };
            match edit {
                Edit::Move(Step::Left) => self.step[0] = -1,
                Edit::Move(Step::Right) => self.step[0] = 1,
                _ => {}
            }
            self.edits.push(edit);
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
        window.cursor = [4.0, 5.0];
        for typed in [Typed::Text('ж'), Typed::Backspace, Typed::Enter] {
            window.typed.push(Stroke {
                typed,
                modifiers: Modifiers::default(),
            });
        }
        let mut input = UiInput::default();
        input.read(&window, 0.1);
        assert!(input.down && input.accept && !input.back);
        assert_eq!((input.pointer, input.step), (Some([4.0, 5.0]), [0, 1]));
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
        input.read(&window, 0.1);
        let word = Edit::Select(Step::WordLeft);
        assert_eq!(input.edits, [word, word, Edit::Erase, Edit::Cut]);
        window.captured = true;
        window.end_frame();
        input.read(&window, 0.1);
        assert!(input.down && !input.accept && input.pointer.is_none() && input.edits.is_empty());
    }
}
