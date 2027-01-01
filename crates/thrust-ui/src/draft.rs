use crate::writing::{Caret, Past};
use crate::{Color, Edit, Pen, Rect, Tile};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub area: Rect,
    pub clip: Rect,
    pub size: f32,
    pub bar: f32,
    pub text: Color,
    pub chosen: Color,
    pub caret: Color,
    pub blink: bool,
}

#[derive(Default)]
pub struct Draft {
    text: String,
    caret: Caret,
    shift: f32,
    past: Past,
}

pub(crate) fn nearest(pen: &mut dyn Pen, text: &str, size: f32, x: f32) -> usize {
    let ends = text.char_indices().map(|(place, _)| place).chain([text.len()]);
    let mut best = (f32::MAX, 0);
    for end in ends {
        let off = (pen.width(&text[..end], size) - x).abs();
        if off < best.0 {
            best = (off, end);
        }
    }
    best.1
}

pub(crate) fn pasted(text: &str, lines: bool) -> impl Iterator<Item = char> + '_ {
    let text = if lines { text } else { text.trim() };
    let spaced = move |letter: char| match letter {
        '\n' if lines => '\n',
        _ if letter.is_whitespace() => ' ',
        _ => letter,
    };
    text.chars().filter(|letter| *letter != '\r').map(spaced)
}

fn flat(pen: &mut dyn Pen, place: Rect, color: Color) {
    pen.tile(&Tile {
        place,
        radius: 0.0,
        border: 0.0,
        color,
        edge: color,
    });
}

impl Line {
    pub(crate) fn show(&self, pen: &mut dyn Pen, text: &str, caret: Caret, shift: &mut f32) -> Rect {
        let caret = caret.kept(text);
        let ([left, top, width, height], size) = (self.area, self.size);
        let whole = pen.width(text, size);
        let mut along = |place: usize| pen.width(&text[..place], size);
        let (at, from) = (along(caret.place), along(caret.from));
        *shift = shift.max(at + self.bar - width).min(at);
        *shift = shift.clamp(0.0, (whole + self.bar - width).max(0.0));
        let high = size * 1.2;
        let upper = top + (height - high) * 0.5;
        let bar = [left + at - *shift, upper, self.bar, high];
        if self.clip[2] <= 0.0 || self.clip[3] <= 0.0 {
            return bar;
        }
        pen.clip(Some(self.clip));
        if at != from {
            let start = left + at.min(from) - *shift;
            flat(pen, [start, upper, (at - from).abs(), high], self.chosen);
        }
        let baseline = top + height * 0.5 + size * 0.35;
        pen.text(text, [left - *shift, baseline], size, self.text);
        if self.blink {
            flat(pen, bar, self.caret);
        }
        bar
    }
}

impl Draft {
    pub fn new(text: &str, whole: bool) -> Self {
        let from = if whole { 0 } else { text.len() };
        Self {
            text: text.to_owned(),
            caret: Caret {
                place: text.len(),
                from,
            },
            ..Self::default()
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn into_text(self) -> String {
        self.text
    }

    pub fn caret(&self) -> usize {
        self.caret.place
    }

    pub fn chosen(&self) -> &str {
        &self.text[self.caret.range()]
    }

    pub fn rewrite(&mut self, text: &str, caret: usize) {
        let before = (std::mem::replace(&mut self.text, text.to_owned()), self.caret);
        self.past.remember(before);
        self.caret = Caret::at(caret).kept(text);
    }

    pub fn edit(&mut self, edit: Edit, most: usize) -> Option<String> {
        if let Edit::Undo | Edit::Redo = edit {
            let back = edit == Edit::Undo;
            self.past.travel(&mut self.text, &mut self.caret, back);
            return None;
        }
        let mut copied = None;
        self.change(|text, caret| caret.edit(text, edit, most, &mut copied));
        copied
    }

    pub fn paste(&mut self, text: &str, most: usize, lines: bool) {
        self.change(|own, caret| caret.write(own, pasted(text, lines), most));
    }

    fn change(&mut self, change: impl FnOnce(&mut String, &mut Caret)) {
        let before = (self.text.clone(), self.caret);
        change(&mut self.text, &mut self.caret);
        if self.text != before.0 {
            self.past.remember(before);
        }
    }

    pub fn point(&mut self, pen: &mut dyn Pen, size: f32, x: f32, choose: bool) {
        let place = nearest(pen, &self.text, size, x + self.shift);
        self.caret.place = place;
        if !choose {
            self.caret.from = place;
        }
    }

    pub fn show(&mut self, pen: &mut dyn Pen, line: &Line) {
        line.show(pen, &self.text, self.caret, &mut self.shift);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Ruler, Step};

    #[test]
    fn a_draft_is_typed_chosen_pasted_and_taken_back() {
        let mut draft = Draft::new("old", true);
        for letter in "новый мир".chars() {
            draft.edit(Edit::Write(letter), 64);
        }
        draft.edit(Edit::Select(Step::WordLeft), 64);
        assert_eq!((draft.text(), draft.chosen()), ("новый мир", "мир"));
        assert_eq!(draft.edit(Edit::Cut, 64).as_deref(), Some("мир"));
        draft.paste("дом\nи сад ", 64, false);
        assert_eq!(draft.text(), "новый дом и сад");
        draft.edit(Edit::Undo, 64);
        draft.edit(Edit::Undo, 64);
        assert_eq!(draft.text(), "новый мир");
        draft.edit(Edit::Redo, 64);
        assert_eq!(draft.text(), "новый ");
        draft.rewrite("ab", usize::MAX);
        assert_eq!((draft.text(), draft.caret()), ("ab", 2));
        let mut ruler = Ruler;
        let half = ruler.width("a", 20.0);
        draft.point(&mut ruler, 20.0, half, false);
        draft.point(&mut ruler, 20.0, half * 9.0, true);
        assert_eq!((draft.caret(), draft.chosen()), (2, "b"));
    }
}
