#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edit {
    Write(char),
    Left,
    Right,
    Home,
    End,
    Erase,
    Delete,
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
}

#[cfg(feature = "window")]
impl UiInput {
    pub fn read(&mut self, input: &thrust_platform::Input, delta: f32) {
        use thrust_platform::{Key, Typed};
        self.edits.clear();
        self.step = [0; 2];
        self.delta = delta;
        self.pointer = (!input.captured).then_some(input.cursor);
        self.down = input.held(Key::Click);
        self.scroll = input.scroll;
        self.accept = input.pressed(Key::Accept);
        self.back = input.pressed(Key::Escape);
        for stroke in &input.typed {
            let edit = match stroke.typed {
                Typed::Text(letter) => Edit::Write(letter),
                Typed::Left => Edit::Left,
                Typed::Right => Edit::Right,
                Typed::Home => Edit::Home,
                Typed::End => Edit::End,
                Typed::Backspace => Edit::Erase,
                Typed::Delete => Edit::Delete,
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
                Edit::Left => self.step[0] = -1,
                Edit::Right => self.step[0] = 1,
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
        window.captured = true;
        window.end_frame();
        input.read(&window, 0.1);
        assert!(input.down && !input.accept && input.pointer.is_none() && input.edits.is_empty());
    }
}
