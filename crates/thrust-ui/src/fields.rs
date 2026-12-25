use crate::ui::Ui;
use crate::{Edit, Pen};

const BLINK: f32 = 1.1;

fn before(text: &str, caret: usize) -> usize {
    text[..caret]
        .char_indices()
        .next_back()
        .map_or(0, |(place, _)| place)
}

fn after(text: &str, caret: usize) -> usize {
    text[caret..]
        .chars()
        .next()
        .map_or(caret, |letter| caret + letter.len_utf8())
}

pub(crate) fn edit(text: &mut String, caret: &mut usize, edit: Edit, most: usize) {
    match edit {
        Edit::Write(letter) => {
            if !letter.is_control() && text.chars().count() < most {
                text.insert(*caret, letter);
                *caret += letter.len_utf8();
            }
        }
        Edit::Left => *caret = before(text, *caret),
        Edit::Right => *caret = after(text, *caret),
        Edit::Home => *caret = 0,
        Edit::End => *caret = text.len(),
        Edit::Erase => {
            if *caret > 0 {
                *caret = before(text, *caret);
                text.remove(*caret);
            }
        }
        Edit::Delete => {
            if *caret < text.len() {
                text.remove(*caret);
            }
        }
    }
}

fn nearest(pen: &mut dyn Pen, text: &str, size: f32, x: f32) -> usize {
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

impl Ui<'_> {
    pub fn field(&mut self, text: &str, value: &mut String, most: usize) -> bool {
        let place = self.space(self.look.row);
        let id = self.id(text);
        let was = self.memory.editing == Some(id);
        let touch = self.touch(id, place, was);
        let size = self.letters();
        let [left, top, width, height] = self.inside(place);
        let name = width * 0.4;
        let area = [left + name, top, width - name, height];
        if touch.clicked && !was {
            self.memory.editing = Some(id);
            self.memory.caret = value.len();
            if let Some([x, _]) = self.input.pointer.filter(|_| !touch.focused) {
                self.memory.caret = nearest(self.pen, value, size, x - area[0]);
            }
        }
        let mut accepted = false;
        if was {
            let mut caret = self.memory.caret.min(value.len());
            while !value.is_char_boundary(caret) {
                caret -= 1;
            }
            for change in &self.input.edits {
                edit(value, &mut caret, *change, most);
            }
            self.memory.caret = caret;
            accepted = self.input.accept;
            if accepted || self.input.back {
                self.memory.editing = None;
            }
        }
        self.body(id, place, touch);
        let paint = &self.look.paint;
        let pad = self.look.px(4.0);
        let box_place = [area[0] - pad, top + pad, area[2] + pad * 2.0, height - pad * 2.0];
        let editing = self.memory.editing == Some(id);
        let border = if editing { 1.5 } else { 0.0 };
        self.frame(box_place, paint.panel, paint.accent, border);
        self.write(
            text,
            [left, top, name - pad * 2.0, height],
            0.0,
            size,
            self.text_color(),
        );
        self.write(value, area, 0.0, size, self.text_color());
        if editing {
            self.memory.blink = (self.memory.blink + self.input.delta) % BLINK;
            self.memory.unsettle();
            if self.memory.blink < BLINK * 0.6 || !self.input.edits.is_empty() {
                let along = self.pen.width(&value[..self.memory.caret], size).min(area[2]);
                let high = size * 1.2;
                let bar = [
                    area[0] + along,
                    top + (height - high) * 0.5,
                    self.look.px(2.0),
                    high,
                ];
                self.tile(bar, 0.0, paint.accent);
            }
        }
        accepted
    }
}
