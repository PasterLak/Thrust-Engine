use crate::look::faded;
use crate::memory::mark;
use crate::panels::BAR;
use crate::ui::{Role, Touch, Ui};
use crate::{Color, Part};
use std::fmt::Write;
use std::ops::RangeInclusive;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Column<'a> {
    pub name: &'a str,
    pub part: Part,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sort {
    pub column: usize,
    pub down: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rows {
    pub count: usize,
    pub sort: Sort,
    pub chosen: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curve<'a> {
    pub name: &'a str,
    pub values: &'a [f32],
    pub color: Color,
}

const MOST_COLUMNS: usize = 16;
const ROW: f32 = 0.8;
const TICKS: usize = 4;

impl Ui<'_> {
    pub fn table(
        &mut self,
        name: &str,
        height: f32,
        columns: &[Column<'_>],
        rows: &mut Rows,
        mut cell: impl FnMut(&mut Ui<'_>, usize, usize),
    ) -> bool {
        let mut parts = [Part::Share(1.0); MOST_COLUMNS];
        let used = columns.len().min(MOST_COLUMNS);
        for (part, column) in parts.iter_mut().zip(columns) {
            *part = column.part;
        }
        let (row, before) = (self.look.row * ROW, *rows);
        let Rows { count, sort, chosen } = rows;
        let count = *count;
        let parent = self.flow.parent;
        self.flow.parent = mark(parent, (name, "table"));
        let body = (height - row - self.look.gap).max(row);
        let whole = (self.look.px(row) + self.look.px(1.0)) * count as f32;
        let width = self.flow.width;
        if whole > self.look.px(body) {
            self.flow.width -= self.look.px(BAR) * 2.0;
        }
        self.columns(&parts[..used], |ui, index| {
            let place = ui.space(row);
            let id = ui.id((index, "column"));
            let touch = ui.touch(id, place);
            ui.note(Role::Button, columns[index].name, place, false, 0.0);
            ui.body(id, place, touch);
            let sorted = sort.column == index;
            let [left, top, width, height] = ui.inside(place);
            let sign = if sorted { ui.letters() } else { 0.0 };
            let label = [left, top, (width - sign).max(0.0), height];
            let (paint, size) = (ui.look.paint, ui.letters());
            let color = if sorted { paint.text } else { paint.faint };
            ui.write(columns[index].name, label, 0.0, size, color);
            if sorted {
                ui.arrow([left + width - sign, top, sign, height], !sort.down);
            }
            if touch.clicked {
                sort.down = sorted && !sort.down;
                sort.column = index;
            }
        });
        self.flow.width = width;
        let look = self.look;
        self.look.gap = 1.0;
        self.list("rows", body, [count, row as usize], |ui, index| {
            ui.look.gap = look.gap;
            let top = ui.flow.y;
            let place = ui.space(row);
            let id = ui.id("line");
            let touch = ui.touch(id, place);
            let lit = *chosen == Some(index);
            if lit || touch.hovered || touch.focused {
                let color = if lit {
                    ui.look.paint.lit
                } else {
                    ui.look.paint.widget
                };
                ui.tile(place, ui.look.px(4.0), color);
            }
            if touch.focused {
                ui.boxed(place, [0; 4], ui.look.paint.accent, 2.0);
            }
            if touch.clicked {
                *chosen = Some(index);
            }
            ui.flow.y = top;
            ui.columns(&parts[..used], |ui, column| cell(ui, index, column));
            ui.look.gap = 1.0;
        });
        self.look = look;
        self.flow.parent = parent;
        *rows != before
    }

    pub fn cell(&mut self, text: &str) {
        let place = self.space(self.look.row * ROW);
        let inner = self.inside(place);
        self.write(text, inner, 0.0, self.letters(), self.text_color());
    }

    pub fn branch(&mut self, text: &str, chosen: bool, fill: Option<&mut dyn FnMut(&mut Ui<'_>)>) -> Touch {
        let place = self.space(self.look.row * ROW);
        let id = self.id(text);
        let mut touch = self.sense(id, place, fill.is_some());
        self.note(Role::Button, text, place, false, 0.0);
        let frame = self.memory.frame;
        let side = self.letters();
        let sign = [place[0], place[1], side * 1.4, place[3]];
        let open = fill.is_some() && {
            let on_sign = touch.clicked && !touch.focused && self.is_over(sign);
            let step = if touch.focused { self.input.step[0] } else { 0 };
            let open = self.memory.opened.hold(mark(id, "open"), frame);
            *open = match step {
                0 => *open ^ (on_sign || touch.twice),
                step => step > 0,
            };
            touch.clicked &= !on_sign;
            *open
        };
        let paint = self.look.paint;
        if chosen || touch.hovered || touch.focused {
            let color = if chosen { paint.lit } else { paint.widget };
            self.tile(place, self.look.px(4.0), color);
        }
        if touch.focused {
            self.boxed(place, [0; 4], paint.accent, 2.0);
        }
        if fill.is_some() {
            let shown = if open { "−" } else { "+" };
            self.write(shown, sign, 0.5, side, paint.accent);
        }
        let label = [
            place[0] + sign[2],
            place[1],
            (place[2] - sign[2]).max(0.0),
            place[3],
        ];
        self.write(text, label, 0.0, side, self.text_color());
        if let Some(fill) = fill.filter(|_| open) {
            let (before, inset) = (self.flow, self.look.px(self.look.letters));
            self.flow.left += inset;
            self.flow.width -= inset;
            self.flow.parent = mark(id, "inside");
            fill(self);
            self.flow = crate::ui::Flow {
                y: self.flow.y,
                ..before
            };
        }
        touch
    }

    pub fn graph(&mut self, height: f32, range: RangeInclusive<f32>, curves: &[Curve<'_>]) {
        let area = self.space(height);
        let paint = self.look.paint;
        let (low, high) = (*range.start(), *range.end());
        let size = self.letters() * 0.85;
        let axis = self.look.px(52.0).min(area[2] * 0.3);
        let half = size * 0.7;
        let legend = if curves.iter().any(|curve| !curve.name.is_empty()) {
            size * 1.8
        } else {
            half
        };
        let place = [
            area[0] + axis,
            area[1] + legend,
            (area[2] - axis).max(1.0),
            (area[3] - legend - half).max(1.0),
        ];
        self.tile(place, 0.0, faded(paint.widget, 0.6));
        let mut shown = std::mem::take(&mut self.memory.writing.number);
        let step = (high - low) / TICKS as f32;
        let digits = usize::from(step.abs() < 10.0) + usize::from(step.abs() < 1.0);
        for tick in 0..=TICKS {
            let part = tick as f32 / TICKS as f32;
            let y = (place[1] + place[3] * (1.0 - part)).round();
            self.tile([place[0], y, place[2], 1.0], 0.0, faded(paint.edge, 0.6));
            shown.clear();
            let _ = write!(shown, "{:.*}", digits, low + (high - low) * part);
            let label = [area[0], y - half, axis - self.look.px(6.0), half * 2.0];
            self.write(&shown, label, 1.0, size, paint.faint);
        }
        let mut left = place[0];
        for curve in curves {
            self.curve(place, [low, high], curve);
            let wide = self.text_width(curve.name, size).ceil();
            self.tile([left, area[1] + half * 0.6, half, half], half * 0.5, curve.color);
            let room = (place[0] + place[2] - left - half * 1.5).max(0.0);
            let label = [left + half * 1.5, area[1], wide.min(room), half * 2.0];
            self.write(curve.name, label, 0.0, size, paint.text);
            left += wide + half * 3.5;
        }
        if let Some([x, _]) = self.input.pointer.filter(|_| self.is_over(place)) {
            self.tile([x.round(), place[1], 1.0, place[3]], 0.0, paint.faint);
            for (index, curve) in curves.iter().enumerate() {
                let last = curve.values.len().saturating_sub(1);
                let at = ((x - place[0]) / place[2] * last as f32).round() as usize;
                let Some(value) = curve.values.get(at.min(last)) else {
                    continue;
                };
                shown.clear();
                let _ = write!(shown, "{:.*}", digits + 1, value);
                let wide = self.text_width(&shown, size).ceil();
                let after = x + half + wide < place[0] + place[2];
                let own = if after { x + half } else { x - half - wide };
                let label = [own, place[1] + half * 2.0 * index as f32, wide, half * 2.0];
                self.write(&shown, label, 0.0, size, curve.color);
            }
        }
        self.memory.writing.number = shown;
        self.rests_at(place);
    }

    fn curve(&mut self, [left, top, width, height]: crate::Rect, [low, high]: [f32; 2], curve: &Curve<'_>) {
        let values = curve.values;
        if values.len() < 2 || high <= low {
            return;
        }
        let thick = self.look.px(2.0).max(1.0);
        let steps = (width / thick).floor().max(1.0) as usize;
        let at = |step: usize| {
            let part = step as f32 / steps as f32 * (values.len() - 1) as f32;
            let index = (part as usize).min(values.len() - 2);
            let value = values[index] + (values[index + 1] - values[index]) * (part - index as f32);
            top + height * (1.0 - ((value - low) / (high - low)).clamp(0.0, 1.0))
        };
        let mut from = at(0);
        for step in 0..steps {
            let to = at(step + 1);
            let start = (from.min(to) - thick * 0.5).max(top);
            let end = (from.max(to) + thick * 0.5).min(top + height);
            let place = [left + thick * step as f32, start, thick, (end - start).max(1.0)];
            self.tile(place, 0.0, curve.color);
            from = to;
        }
    }
}
