use crate::{Edit, Rect, Step};

const MOST_UNDO: usize = 128;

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
        Step::Up | Step::Down => caret,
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

    pub fn range(self) -> std::ops::Range<usize> {
        self.place.min(self.from)..self.place.max(self.from)
    }

    pub fn kept(self, text: &str) -> Self {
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

    pub fn write(&mut self, text: &mut String, letters: impl Iterator<Item = char>, most: usize) {
        self.cut(text);
        let room = most.saturating_sub(text.chars().count());
        for letter in letters
            .filter(|letter| !letter.is_control() || *letter == '\n')
            .take(room)
        {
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
            Edit::Undo | Edit::Redo => {}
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

#[derive(Default)]
pub(crate) struct Writing {
    pub id: Option<u64>,
    pub left: Option<u64>,
    pub edited: Option<u64>,
    pub caret: Caret,
    pub shift: f32,
    pub blink: f32,
    pub draft: String,
    pub number: String,
    pub composed: String,
    pub at: Option<Rect>,
    pub copied: Option<String>,
    pub accepted: Option<u64>,
    pub done: Option<u64>,
    before: String,
    pub past: Past,
}

#[derive(Default)]
pub(crate) struct Past {
    behind: Vec<(String, Caret)>,
    ahead: Vec<(String, Caret)>,
}

impl Writing {
    pub fn begin(&mut self, id: u64, text: &str, caret: Caret) {
        if self.id != Some(id) {
            self.before.clear();
            self.before.push_str(text);
            self.past.clear();
            self.shift = 0.0;
        }
        (self.id, self.edited, self.caret) = (Some(id), Some(id), caret);
        self.blink = 0.0;
    }

    pub fn end(&mut self, id: u64) {
        (self.id, self.left) = (None, Some(id));
    }

    pub fn give_back(&self, text: &mut String) {
        text.clear();
        text.push_str(&self.before);
    }

    pub fn rest(&mut self) {
        self.edited = self.edited.filter(|_| self.id.is_some());
        (self.accepted, self.done) = (None, None);
    }
}

impl Past {
    fn clear(&mut self) {
        self.behind.clear();
        self.ahead.clear();
    }

    pub fn remember(&mut self, before: (String, Caret)) {
        if self.behind.len() == MOST_UNDO {
            self.behind.remove(0);
        }
        self.behind.push(before);
        self.ahead.clear();
    }

    pub fn travel(&mut self, text: &mut String, caret: &mut Caret, back: bool) {
        let (from, to) = if back {
            (&mut self.behind, &mut self.ahead)
        } else {
            (&mut self.ahead, &mut self.behind)
        };
        if let Some((next, place)) = from.pop() {
            to.push((std::mem::replace(text, next), std::mem::replace(caret, place)));
        }
    }
}
