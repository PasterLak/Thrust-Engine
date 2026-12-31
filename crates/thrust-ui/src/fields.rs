use crate::memory::{Carried, NOTHING, mark};
use crate::texts::Row;
use crate::ui::{Role, Touch, Ui, common};
use crate::writing::Caret;
use crate::{Edit, Pen, Rect, Step};
use std::fmt::Write;
use std::ops::RangeInclusive;

pub(crate) use crate::writing::Writing;

const BLINK: f32 = 1.1;
const LINE: f32 = 1.4;
const DRAG: f32 = 6.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Number<'a> {
    pub range: RangeInclusive<f64>,
    pub step: f64,
    pub decimals: usize,
    pub unit: &'a str,
}

impl Default for Number<'_> {
    fn default() -> Self {
        Self {
            range: f64::MIN..=f64::MAX,
            step: 1.0,
            decimals: 2,
            unit: "",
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
    pub fn accepted(&self) -> bool {
        self.last
            .is_some_and(|(id, _)| self.memory.writing.accepted == Some(id))
    }

    pub fn finished(&self) -> bool {
        self.last
            .is_some_and(|(id, _)| self.memory.writing.done == Some(id))
    }

    pub fn write_in(&mut self, name: &str) {
        let id = mark(self.flow.parent, name);
        if self.memory.writing.id != Some(id) {
            self.memory.writing.begin(id, "", Caret::at(usize::MAX));
        }
    }

    pub fn field(&mut self, text: &str, value: &mut String, most: usize) -> bool {
        let place = self.space(self.look.row);
        let id = self.id(text);
        let was = self.memory.writing.id == Some(id);
        let touch = self.sense(id, place, was);
        self.note(Role::Field, text, place, false, 0.0);
        let area = self.field_area(id, text, place, touch);
        self.point(id, value, area, touch);
        let changed = self.type_line(id, value, most, was);
        self.field_box(id, area, place);
        self.show_line(id, value, area);
        changed
    }

    fn field_area(&mut self, id: u64, text: &str, place: Rect, touch: Touch) -> Rect {
        self.body(id, place, touch);
        let [left, top, width, height] = self.inside(place);
        let (pad, size) = (self.look.px(4.0), self.letters());
        let name = if text.is_empty() { 0.0 } else { width * 0.4 };
        let label = [left, top, (name - pad * 2.0).max(0.0), height];
        self.write(text, label, 0.0, size, self.text_color());
        [left + name, top, width - name, height]
    }

    fn field_box(&mut self, id: u64, area: Rect, place: Rect) {
        let pad = self.look.px(4.0);
        let paint = self.look.paint;
        let border = if self.memory.writing.id == Some(id) {
            1.5
        } else {
            0.0
        };
        let (panel, accent) = (paint.panel, paint.accent);
        let shown = [
            area[0] - pad,
            place[1] + pad,
            area[2] + pad * 2.0,
            place[3] - pad * 2.0,
        ];
        self.boxed(shown, panel, accent, border);
    }

    fn show_line(&mut self, id: u64, value: &str, area: Rect) {
        let size = self.letters();
        if self.memory.writing.id == Some(id) {
            self.show_edited(value, area, size);
        } else {
            self.write(value, area, 0.0, size, self.text_color());
        }
    }

    fn point(&mut self, id: u64, value: &str, area: Rect, touch: Touch) {
        let size = self.letters();
        if touch.clicked && touch.focused {
            let all = Caret {
                place: value.len(),
                from: 0,
            };
            self.memory.writing.begin(id, value, all);
        }
        let selects = touch.pressed || touch.held && self.memory.writing.id == Some(id);
        if let Some([x, _]) = self.input.pointer.filter(|_| selects) {
            if touch.pressed && self.memory.writing.edited != Some(id) {
                self.memory.writing.shift = 0.0;
            }
            let shift = self.memory.writing.shift;
            let place = nearest(self.pen, value, size, x - area[0] + shift);
            if touch.twice {
                let all = Caret {
                    place: value.len(),
                    from: 0,
                };
                self.memory.writing.begin(id, value, all);
            } else if touch.pressed {
                self.memory.writing.begin(id, value, Caret::at(place));
                self.memory.writing.shift = shift;
            } else if self.memory.grabbed_at[0] != x {
                self.memory.writing.caret.place = place;
            }
        }
    }

    fn type_line(&mut self, id: u64, value: &mut String, most: usize, was: bool) -> bool {
        if self.memory.writing.left == Some(id) && self.memory.writing.id != Some(id) {
            self.memory.writing.done = Some(id);
        }
        if !was || self.memory.writing.id != Some(id) {
            return false;
        }
        if self.input.back {
            let given = &mut self.memory.writing;
            let changed = {
                let before = value.clone();
                given.give_back(value);
                before != *value
            };
            given.end(id);
            given.done = Some(id);
            return changed;
        }
        let changed = self.change(value, most, false);
        if self.input.accept {
            let writing = &mut self.memory.writing;
            writing.end(id);
            (writing.accepted, writing.done) = (Some(id), Some(id));
        }
        changed
    }

    fn change(&mut self, value: &mut String, most: usize, lines: bool) -> bool {
        let writing = &mut self.memory.writing;
        writing.caret = writing.caret.kept(value);
        if self.input.edits.is_empty() && self.input.pasted.is_empty() && !(lines && self.input.accept) {
            return false;
        }
        writing.blink = 0.0;
        let old = (value.clone(), writing.caret);
        let mut caret = writing.caret;
        let mut travelled = false;
        for edit in &self.input.edits {
            match edit {
                Edit::Undo | Edit::Redo => {
                    writing.travel(value, &mut caret, *edit == Edit::Undo);
                    travelled = true;
                }
                _ => caret.edit(value, *edit, most, &mut writing.copied),
            }
        }
        if !self.input.pasted.is_empty() {
            let spaced = |letter: char| match letter {
                '\n' if lines => '\n',
                _ if letter.is_whitespace() => ' ',
                _ => letter,
            };
            let pasted = if lines {
                self.input.pasted.as_str()
            } else {
                self.input.pasted.trim()
            };
            let pasted = pasted.chars().filter(|letter| *letter != '\r').map(spaced);
            caret.write(value, pasted, most);
        }
        if lines && self.input.accept {
            caret.write(value, ['\n'].into_iter(), most);
        }
        writing.caret = caret.kept(value);
        let changed = *value != old.0;
        if changed && !travelled {
            writing.remember(old);
        }
        changed
    }

    fn blinks(&mut self) -> bool {
        self.memory.writing.blink = (self.memory.writing.blink + self.input.delta) % BLINK;
        self.memory.unsettle();
        self.memory.writing.blink < BLINK * 0.6
    }

    fn show_edited(&mut self, value: &str, area: Rect, size: f32) {
        let caret = self.memory.writing.caret.kept(value);
        let whole = self.pen.width(value, size);
        let bar = self.look.px(2.0).max(1.0);
        let mut along = |place: usize| self.pen.width(&value[..place], size);
        let (at, from) = (along(caret.place), along(caret.from));
        let shift = self.memory.writing.shift.max(at + bar - area[2]).min(at);
        let shift = shift.clamp(0.0, (whole + bar - area[2]).max(0.0));
        self.memory.writing.shift = shift;
        let high = size * 1.2;
        let top = area[1] + (area[3] - high) * 0.5;
        let clip = common(area, self.flow.clip);
        self.pen.clip(Some(clip));
        let (lit, accent) = (self.look.paint.lit, self.look.paint.accent);
        if at != from {
            let start = area[0] + at.min(from) - shift;
            self.tile([start, top, (at - from).abs(), high], 0.0, lit);
        }
        if clip[2] > 0.0 && clip[3] > 0.0 {
            let baseline = area[1] + area[3] * 0.5 + size * 0.35;
            let color = self.text_color();
            self.pen.text(value, [area[0] - shift, baseline], size, color);
        }
        if self.blinks() {
            self.tile([area[0] + at - shift, top, bar, high], 0.0, accent);
        }
        self.restore_clip();
    }

    pub fn number(&mut self, text: &str, value: &mut f64, number: &Number<'_>) -> bool {
        let place = self.space(self.look.row);
        let id = self.id(text);
        let was = self.memory.writing.id == Some(id);
        let touch = self.sense(id, place, true);
        self.note(Role::Field, text, place, false, 0.0);
        let area = self.field_area(id, text, place, touch);
        let before = *value;
        let mut draft = std::mem::take(&mut self.memory.writing.draft);
        if was {
            self.point(id, &draft, area, touch);
            self.type_line(id, &mut draft, 32, was);
        } else if touch.clicked {
            draft.clear();
            let _ = write!(draft, "{:.*}", number.decimals, *value);
            let all = Caret {
                place: draft.len(),
                from: 0,
            };
            self.memory.writing.begin(id, &draft, all);
        } else if touch.held
            && let Some([x, _]) = self.input.pointer
        {
            let step = self.look.px(DRAG).max(1.0);
            let steps = ((x - self.memory.grabbed_at[0]) / step).trunc();
            if steps != 0.0 {
                *value += f64::from(steps) * number.step;
                self.memory.grabbed_at[0] += steps * step;
                self.memory.writing.left = None;
                self.memory.carried = Some(Carried {
                    payload: NOTHING,
                    picture: None,
                });
            }
        } else if touch.focused {
            *value += f64::from(self.input.step[0]) * number.step;
        }
        if self.memory.writing.left == Some(id) && !self.input.back {
            let typed = draft.trim().replace(',', ".").parse::<f64>().ok();
            *value = typed.filter(|typed| typed.is_finite()).unwrap_or(*value);
            self.memory.writing.done = Some(id);
        }
        *value = value.max(*number.range.start()).min(*number.range.end());
        self.field_box(id, area, place);
        if self.memory.writing.id == Some(id) {
            self.show_line(id, &draft, area);
        } else {
            let mut shown = std::mem::take(&mut self.memory.writing.number);
            shown.clear();
            let _ = write!(shown, "{:.*}{}", number.decimals, *value, number.unit);
            self.write(&shown, area, 0.0, self.letters(), self.text_color());
            self.memory.writing.number = shown;
        }
        self.memory.writing.draft = draft;
        *value != before
    }

    pub fn area(&mut self, name: &str, value: &mut String, height: f32, most: usize) -> bool {
        let place = self.space(height);
        let id = self.id(name);
        let was = self.memory.writing.id == Some(id);
        let touch = self.sense(id, place, was);
        self.note(Role::Field, name, place, false, 0.0);
        let (pad, size) = (self.look.px(self.look.gap), self.letters());
        let border = if was { 1.5 } else { 1.0 };
        let paint = self.look.paint;
        let edge = if was || touch.focused {
            paint.accent
        } else {
            paint.edge
        };
        self.boxed(place, paint.widget, edge, border);
        let step = self.look.px(self.look.letters * LINE);
        let inner = [
            place[0] + pad,
            place[1] + pad,
            place[2] - pad * 2.0,
            place[3] - pad * 2.0,
        ];
        let mut changed = false;
        if touch.clicked && touch.focused {
            self.memory.writing.begin(id, value, Caret::at(value.len()));
        }
        if self.memory.writing.left == Some(id) && self.memory.writing.id != Some(id) {
            self.memory.writing.done = Some(id);
        }
        let known = *self.memory.heights.get(mark(id, "text"), self.memory.frame);
        let followed = self.memory.writing.caret;
        let view = mark(id, "view");
        let last = self.last;
        let gap = std::mem::replace(&mut self.look.gap, 0.0);
        self.view(view, inner, false, |ui| {
            let (room, frame) = (ui.flow.width, ui.memory.frame);
            let origin = [ui.flow.left, ui.flow.y];
            let selects = touch.pressed || touch.held && ui.memory.writing.id == Some(id);
            if let Some([x, y]) = ui.input.pointer.filter(|_| selects) {
                let rows = ui.memory.texts.rows(ui.pen, value, size, room, frame);
                let row = rows[(((y - origin[1]) / step).max(0.0) as usize).min(rows.len() - 1)];
                let at = in_row(ui.pen, value, row, size, x - origin[0]);
                if touch.pressed {
                    ui.memory.writing.begin(id, value, Caret::at(at));
                } else {
                    ui.memory.writing.caret.place = at;
                }
            }
            if was && ui.memory.writing.id == Some(id) {
                if ui.input.back {
                    ui.memory.writing.end(id);
                    ui.memory.writing.done = Some(id);
                } else {
                    for edit in &ui.input.edits {
                        if let Edit::Move(way @ (Step::Up | Step::Down))
                        | Edit::Select(way @ (Step::Up | Step::Down)) = edit
                        {
                            let rows = ui.memory.texts.rows(ui.pen, value, size, room, frame);
                            let caret = ui.memory.writing.caret.kept(value);
                            let place = up_or_down(ui.pen, value, rows, size, caret.place, *way);
                            ui.memory.writing.caret.place = place;
                            if matches!(edit, Edit::Move(_)) {
                                ui.memory.writing.caret.from = place;
                            }
                        }
                    }
                    changed = ui.change(value, most, true);
                }
            }
            let editing = ui.memory.writing.id == Some(id);
            if editing {
                ui.show_chosen(value, origin, size, step);
            }
            let color = ui.text_color();
            ui.lines_of(value, origin, size, step, color);
        });
        self.look.gap = gap;
        self.last = last;
        let editing = self.memory.writing.id == Some(id);
        if editing && (changed || followed != self.memory.writing.caret || known == 0.0) {
            let caret = self.memory.writing.caret.kept(value);
            let frame = self.memory.frame;
            let room = inner[2];
            let rows = self.memory.texts.rows(self.pen, value, size, room, frame);
            let row = row_of(rows, caret.place) as f32;
            let tall = step * rows.len() as f32;
            let [offset, _] = self.memory.scrolls.get(view, frame);
            let low = (row + 1.0) * step - inner[3];
            *offset = offset.max(low).min(row * step);
            *self.memory.heights.get(view, frame) = tall;
            self.memory.unsettle();
        }
        *self.memory.heights.get(mark(id, "text"), self.memory.frame) = 1.0;
        changed
    }

    fn lines_of(&mut self, text: &str, [left, top]: [f32; 2], size: f32, step: f32, color: crate::Color) {
        let (clip, room, frame) = (self.flow.clip, self.flow.width, self.memory.frame);
        let count = self.memory.texts.rows(self.pen, text, size, room, frame).len();
        let first = ((clip[1] - top) / step).floor().max(0.0) as usize;
        let last = ((clip[1] + clip[3] - top) / step).ceil().max(0.0) as usize;
        for index in first..last.min(count) {
            let row = self.memory.texts.rows(self.pen, text, size, room, frame)[index];
            let baseline = top + step * (index as f32 + 0.5) + size * 0.35;
            let line = &text[row.start as usize..row.end as usize];
            self.pen.text(line, [left, baseline], size, color);
        }
        self.flow.y = top + step * count as f32;
    }

    fn show_chosen(&mut self, text: &str, [left, top]: [f32; 2], size: f32, step: f32) {
        let caret = self.memory.writing.caret.kept(text);
        let (room, frame) = (self.flow.width, self.memory.frame);
        let count = self.memory.texts.rows(self.pen, text, size, room, frame).len();
        let chosen = caret.range();
        let (lit, accent) = (self.look.paint.lit, self.look.paint.accent);
        let mut seen = None;
        for index in 0..count {
            let rows = self.memory.texts.rows(self.pen, text, size, room, frame);
            let row = rows[index];
            if index == row_of(rows, caret.place) {
                let at = caret.place.min(row.end as usize).max(row.start as usize);
                let x = self.pen.width(&text[row.start as usize..at], size);
                seen = Some([left + x, top + step * index as f32]);
            }
            let start = chosen.start.max(row.start as usize);
            let end = chosen.end.min(row.end as usize);
            if start < end {
                let from = self.pen.width(&text[row.start as usize..start], size);
                let wide = self.pen.width(&text[start..end], size);
                self.tile([left + from, top + step * index as f32, wide, step], 0.0, lit);
            }
        }
        if let Some([x, y]) = seen.filter(|_| self.blinks()) {
            let bar = self.look.px(2.0).max(1.0);
            self.tile([x, y, bar, step], 0.0, accent);
        }
    }
}

fn row_of(rows: &[Row], place: usize) -> usize {
    let after = rows.partition_point(|row| row.start as usize <= place);
    after.max(1) - 1
}

fn in_row(pen: &mut dyn Pen, text: &str, row: Row, size: f32, x: f32) -> usize {
    let start = row.start as usize;
    start + nearest(pen, &text[start..row.end as usize], size, x)
}

fn up_or_down(pen: &mut dyn Pen, text: &str, rows: &[Row], size: f32, place: usize, way: Step) -> usize {
    let now = row_of(rows, place);
    let next = match way {
        Step::Up if now > 0 => now - 1,
        Step::Down if now + 1 < rows.len() => now + 1,
        Step::Up => return 0,
        _ => return text.len(),
    };
    let x = pen.width(&text[rows[now].start as usize..place], size);
    in_row(pen, text, rows[next], size, x)
}
