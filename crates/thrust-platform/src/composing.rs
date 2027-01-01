use crate::input::MOST_TEXT;
use crate::{Input, Modifiers, Stroke, Typed, Window};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{Ime, KeyEvent};
use winit::keyboard::{Key, NamedKey};

pub(crate) fn belongs_to_method(event: &KeyEvent) -> bool {
    event.logical_key == Key::Named(NamedKey::Process)
}

impl Window {
    pub fn write_at(&self, place: Option<[f32; 4]>) {
        let place = place.map(|place| place.map(|side| side.round() as i32));
        let before = self.replace_writing(place);
        if before == place {
            return;
        }
        if before.is_some() != place.is_some() {
            self.raw().set_ime_allowed(place.is_some());
        }
        if let Some([left, top, width, height]) = place {
            let [width, height] = [width, height].map(|side| side.max(1) as u32);
            self.raw()
                .set_ime_cursor_area(PhysicalPosition::new(left, top), PhysicalSize::new(width, height));
        }
    }
}

impl Input {
    pub fn composing(&self) -> &str {
        &self.composing
    }

    pub fn compose(&mut self, text: &str) {
        self.composing.clear();
        self.composing.push_str(text);
    }

    pub(crate) fn ime(&mut self, event: &Ime) {
        match event {
            Ime::Enabled => {}
            Ime::Disabled => self.composing.clear(),
            Ime::Preedit(text, _) => self.compose(text),
            Ime::Commit(text) => {
                self.composing.clear();
                let room = MOST_TEXT.saturating_sub(self.typed.len());
                let letters = text.chars().filter(|letter| !letter.is_control());
                self.typed.extend(letters.take(room).map(|letter| Stroke {
                    typed: Typed::Text(letter),
                    modifiers: Modifiers::default(),
                }));
                self.write(text);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_shown_while_it_is_chosen_and_typed_when_it_is_done() {
        let mut input = Input::default();
        input.ime(&Ime::Enabled);
        input.ime(&Ime::Preedit("ni hao".into(), Some((6, 6))));
        input.end_frame();
        assert_eq!((input.composing(), input.typed.len()), ("ni hao", 0));
        input.ime(&Ime::Preedit(String::new(), None));
        input.ime(&Ime::Commit("你好".into()));
        let typed: Vec<_> = input.typed.iter().map(|stroke| stroke.typed).collect();
        assert_eq!(typed, [Typed::Text('你'), Typed::Text('好')]);
        assert_eq!((input.composing(), input.text()), ("", "你好"));
        input.ime(&Ime::Preedit("x".into(), None));
        input.ime(&Ime::Disabled);
        assert_eq!(input.composing(), "");
    }
}
