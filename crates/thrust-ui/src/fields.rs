use crate::ui::{Touch, Ui, common};
use crate::{Edit, Pen, Rect, Step};

const BLINK: f32 = 1.1;

fn before(text: &str, caret: usize) -> usize {
    let mut letters = text[..caret].char_indices();
    letters.next_back().map_or(0, |(place, _)| place)
}

fn after(text: &str, caret: usize) -> usize {
    let letter = text[caret..].chars().next();
    letter.map_or(caret, |letter| caret + letter.len_utf8())
}

fn step(text: &str, caret: usize, step: Step) -> usize {
    let word = |letter: char| letter.is_alphanumeric() || letter == '_';
    match step {
        Step::Left => before(text, caret),
        Step::Right => after(text, caret),
        Step::Home => 0,
        Step::End => text.len(),
        Step::WordLeft => {
            let left = text[..caret].trim_end_matches(|letter| !word(letter));
            left.trim_end_matches(word).len()
        }
        Step::WordRight => {
            let right = text[caret..].trim_start_matches(word);
            text.len() - right.trim_start_matches(|letter| !word(letter)).len()
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) struct Caret {
    pub place: usize,
    pub from: usize,
}

impl Caret {
    pub fn at(place: usize) -> Self {
        Self { place, from: place }
    }

    fn range(self) -> std::ops::Range<usize> {
        self.place.min(self.from)..self.place.max(self.from)
    }

    fn kept(self, text: &str) -> Self {
        let safe = |mut place: usize| {
            place = place.min(text.len());
            while !text.is_char_boundary(place) {
                place -= 1;
            }
            place
        };
        Self {
            place: safe(self.place),
            from: safe(self.from),
        }
    }

    fn cut(&mut self, text: &mut String) {
        let range = self.range();
        *self = Self::at(range.start);
        text.drain(range);
    }

    fn write(&mut self, text: &mut String, letters: impl Iterator<Item = char>, most: usize) {
        self.cut(text);
        let room = most.saturating_sub(text.chars().count());
        for letter in letters.filter(|letter| !letter.is_control()).take(room) {
            text.insert(self.place, letter);
            self.place += letter.len_utf8();
        }
        self.from = self.place;
    }

    pub fn edit(&mut self, text: &mut String, edit: Edit, most: usize, copied: &mut Option<String>) {
        match edit {
            Edit::Write(letter) if letter.is_control() => {}
            Edit::Write(letter) => self.write(text, [letter].into_iter(), most),
            Edit::Select(way) => self.place = step(text, self.place, way),
            Edit::Move(way) => {
                let range = self.range();
                *self = Self::at(match way {
                    Step::Left if !range.is_empty() => range.start,
                    Step::Right if !range.is_empty() => range.end,
                    _ => step(text, self.place, way),
                });
            }
            Edit::All => (self.from, self.place) = (0, text.len()),
            Edit::Erase | Edit::Delete => {
                if self.range().is_empty() {
                    let way = if edit == Edit::Erase {
                        Step::Left
                    } else {
                        Step::Right
                    };
                    self.place = step(text, self.place, way);
                }
                self.cut(text);
            }
            Edit::Copy | Edit::Cut => {
                if !self.range().is_empty() {
                    *copied = Some(text[self.range()].to_owned());
                    if edit == Edit::Cut {
                        self.cut(text);
                    }
                }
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
        self.point(id, value, area, touch);
        let accepted = was && self.change(value, most);
        self.body(id, place, touch);
        let paint = &self.look.paint;
        let pad = self.look.px(4.0);
        let box_place = [area[0] - pad, top + pad, area[2] + pad * 2.0, height - pad * 2.0];
        let editing = self.memory.editing == Some(id);
        let border = if editing { 1.5 } else { 0.0 };
        self.frame(box_place, paint.panel, paint.accent, border);
        let label = [left, top, name - pad * 2.0, height];
        self.write(text, label, 0.0, size, self.text_color());
        if editing {
            self.show_edited(value, area, size);
        } else {
            self.write(value, area, 0.0, size, self.text_color());
        }
        accepted
    }

    fn point(&mut self, id: u64, value: &str, area: Rect, touch: Touch) {
        let size = self.letters();
        let pressed = touch.hovered && self.memory.fresh;
        if touch.clicked && touch.focused {
            self.memory.editing = Some(id);
            self.memory.caret = Caret::at(value.len());
            self.memory.shift = 0.0;
        }
        if let Some([x, _]) = self.input.pointer.filter(|_| pressed || touch.held) {
            if pressed && self.memory.edited != Some(id) {
                self.memory.shift = 0.0;
            }
            let place = nearest(self.pen, value, size, x - area[0] + self.memory.shift);
            if pressed {
                self.memory.editing = Some(id);
                self.memory.caret = Caret::at(place);
            } else if self.memory.editing == Some(id) {
                self.memory.caret.place = place;
            }
        }
        if self.memory.editing == Some(id) {
            self.memory.edited = Some(id);
        }
    }

    fn change(&mut self, value: &mut String, most: usize) -> bool {
        let mut caret = self.memory.caret.kept(value);
        for edit in &self.input.edits {
            caret.edit(value, *edit, most, &mut self.memory.copied);
        }
        if !self.input.pasted.is_empty() {
            let spaced = |letter: char| if letter.is_whitespace() { ' ' } else { letter };
            caret.write(value, self.input.pasted.trim().chars().map(spaced), most);
        }
        self.memory.caret = caret;
        if self.input.accept || self.input.back {
            self.memory.editing = None;
        }
        self.input.accept
    }

    fn show_edited(&mut self, value: &str, area: Rect, size: f32) {
        let caret = self.memory.caret.kept(value);
        let whole = self.pen.width(value, size);
        let bar = self.look.px(2.0);
        let mut along = |place: usize| self.pen.width(&value[..place], size);
        let (at, from) = (along(caret.place), along(caret.from));
        let shift = self.memory.shift.max(at + bar - area[2]).min(at);
        let shift = shift.clamp(0.0, (whole + bar - area[2]).max(0.0));
        self.memory.shift = shift;
        let high = size * 1.2;
        let top = area[1] + (area[3] - high) * 0.5;
        let clip = common(area, self.clip);
        self.pen.clip(Some(clip));
        let paint = &self.look.paint;
        if at != from {
            let start = area[0] + at.min(from) - shift;
            self.tile([start, top, (at - from).abs(), high], 0.0, paint.lit);
        }
        if clip[2] > 0.0 && clip[3] > 0.0 {
            let baseline = area[1] + area[3] * 0.5 + size * 0.35;
            let color = self.text_color();
            self.pen.text(value, [area[0] - shift, baseline], size, color);
        }
        self.memory.blink = (self.memory.blink + self.input.delta) % BLINK;
        self.memory.unsettle();
        if self.memory.blink < BLINK * 0.6 || !self.input.edits.is_empty() {
            self.tile([area[0] + at - shift, top, bar, high], 0.0, paint.accent);
        }
        self.restore_clip();
    }
}
