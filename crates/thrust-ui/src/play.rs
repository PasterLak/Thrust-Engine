use crate::look::faded;
use crate::memory::mark;
use crate::ui::{Role, Touch, Ui, holds};
use crate::{Color, Finger, Picture, PictureId, Rect};
use std::f32::consts::TAU;

const WRITTEN: f32 = 1.6;
const PICTURED: f32 = 0.62;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub at: [f32; 2],
    pub size: f32,
    pub color: Color,
}

impl Ui<'_> {
    fn finger_in(&self, area: Rect) -> Option<Finger> {
        if self.asleep || !self.on_top() {
            return None;
        }
        let mut fingers = self.input.fingers.iter();
        fingers.find(|finger| holds(area, finger.start)).copied()
    }

    pub fn stick(&mut self, name: &str, area: Rect) -> [f32; 2] {
        let id = mark(self.flow.parent, (name, "stick"));
        self.layer(id, area);
        let side = area[2].min(area[3]);
        let middle = [area[0] + area[2] * 0.5, area[1] + area[3] * 0.5];
        let layer = std::mem::replace(&mut self.flow.layer, id);
        let dragged = self.grip(id, area).is_some();
        self.flow.layer = layer;
        let mouse = self
            .input
            .pointer
            .filter(|_| dragged && self.input.fingers.is_empty());
        let at = self.finger_in(area).map(|finger| finger.place).or(mouse);
        let reach = side * 0.35;
        let mut tilt = at.map_or([0.0; 2], |at| {
            [0, 1].map(|axis| (at[axis] - middle[axis]) / reach)
        });
        let length = tilt[0].hypot(tilt[1]);
        if length > 1.0 {
            tilt = tilt.map(|part| part / length);
        }
        let paint = self.look.paint;
        let ring = [middle[0] - side * 0.5, middle[1] - side * 0.5, side, side];
        self.tile(ring, side * 0.5, faded(paint.panel, 0.5));
        let knob = side * 0.4;
        let place = [0, 1].map(|axis| middle[axis] + tilt[axis] * side * 0.3 - knob * 0.5);
        let color = if at.is_some() { paint.accent } else { paint.faint };
        self.tile([place[0], place[1], knob, knob], knob * 0.5, faded(color, 0.8));
        self.note(Role::Other, name, area, false, 0.0);
        tilt
    }

    pub fn round_button(&mut self, text: &str, area: Rect) -> Touch {
        let touch = self.round(text, area);
        let radius = area[2].min(area[3]) * 0.5;
        let size = radius * 0.7;
        let wide = self.text_width(text, size);
        let size = size * (radius * WRITTEN / wide.max(1.0)).min(1.0);
        self.write(text, area, 0.5, size, self.look.paint.text);
        touch
    }

    pub fn round_picture(&mut self, name: &str, id: PictureId, area: Rect) -> Touch {
        let touch = self.round(name, area);
        let [left, top, width, height] = area;
        let side = width.min(height) * PICTURED;
        let place = [
            left + (width - side) * 0.5,
            top + (height - side) * 0.5,
            side,
            side,
        ];
        self.draw(&Picture {
            tint: self.look.paint.text,
            ..Picture::new(id, place)
        });
        touch
    }

    fn round(&mut self, name: &str, area: Rect) -> Touch {
        let id = mark(self.flow.parent, (name, "round"));
        self.layer(id, area);
        let layer = std::mem::replace(&mut self.flow.layer, id);
        let held = self.grip(id, area).is_some() && self.input.down && self.input.fingers.is_empty();
        self.flow.layer = layer;
        let held = held || self.finger_in(area).is_some();
        let frame = self.memory.frame;
        let before = std::mem::replace(self.memory.cells.get(id, frame), f32::from(u8::from(held)));
        let paint = self.look.paint;
        let color = if held { paint.accent } else { paint.panel };
        let radius = area[2].min(area[3]) * 0.5;
        self.tile(area, radius, faded(color, 0.7));
        self.note(Role::Button, name, area, false, 0.0);
        Touch {
            held,
            pressed: held && before == 0.0,
            clicked: !held && before > 0.0,
            ..Touch::default()
        }
    }

    pub fn wheel(&mut self, names: &[impl AsRef<str>], radius: f32, tilt: [f32; 2]) -> Option<usize> {
        let count = names.len();
        if count == 0 {
            return None;
        }
        let size = self.size;
        let middle = [size[0] * 0.5, size[1] * 0.5];
        let radius = self.look.px(radius);
        let far = tilt[0].hypot(tilt[1]);
        let pointer = self
            .input
            .pointer
            .map(|at| [at[0] - middle[0], at[1] - middle[1]]);
        let way = if far > 0.4 {
            Some(tilt)
        } else {
            pointer.filter(|way| way[0].hypot(way[1]) > radius * 0.35)
        };
        let share = TAU / count as f32;
        let chosen = way.map(|[x, y]| {
            let turn = (x.atan2(-y) + share * 0.5).rem_euclid(TAU);
            (turn / share) as usize % count
        });
        let paint = self.look.paint;
        let whole = [
            middle[0] - radius * 1.45,
            middle[1] - radius * 1.45,
            radius * 2.9,
            radius * 2.9,
        ];
        let id = mark(self.flow.parent, "wheel");
        self.layer(id, whole);
        let side = (radius * share.min(1.0) * 0.85).min(radius * 0.75);
        for (index, name) in names.iter().map(AsRef::as_ref).enumerate() {
            let (sin, cos) = (share * index as f32).sin_cos();
            let at = [middle[0] + sin * radius, middle[1] - cos * radius];
            let own = [at[0] - side * 0.5, at[1] - side * 0.5, side, side];
            let lit = chosen == Some(index);
            let color = if lit { paint.accent } else { paint.widget };
            self.tile(own, side * 0.5, color);
            self.note(Role::Slot, name, own, false, 0.0);
            let size = self.letters().min(side * 0.3);
            self.write(
                name,
                [own[0] + 4.0, own[1], side - 8.0, side],
                0.5,
                size,
                paint.text,
            );
        }
        if let Some(name) = chosen.and_then(|index| names.get(index)) {
            let own = [
                middle[0] - radius * 0.6,
                middle[1] - radius * 0.2,
                radius * 1.2,
                radius * 0.4,
            ];
            self.write(name.as_ref(), own, 0.5, self.letters() * 1.2, paint.text);
        }
        chosen
    }

    pub fn marker(&mut self, text: &str, at: [f32; 2], ahead: bool, color: Color) -> bool {
        let safe = self.look.safe(self.size);
        let edge = self.look.px(self.look.margin * 1.5);
        let middle = [safe[0] + safe[2] * 0.5, safe[1] + safe[3] * 0.5];
        let mut way = [at[0] - middle[0], at[1] - middle[1]];
        if !ahead {
            way = way.map(|part| -part);
            if way == [0.0; 2] {
                way = [0.0, 1.0];
            }
        }
        let room = [safe[2] * 0.5 - edge, safe[3] * 0.5 - edge].map(|room| room.max(1.0));
        let over = (way[0].abs() / room[0]).max(way[1].abs() / room[1]);
        let inside = ahead && over <= 1.0;
        let part = if inside { 1.0 } else { 1.0 / over.max(1e-6) };
        let place = [middle[0] + way[0] * part, middle[1] + way[1] * part];
        let side = self.look.px(if inside { 10.0 } else { 16.0 });
        let own = [place[0] - side * 0.5, place[1] - side * 0.5, side, side];
        self.tile(own, side * 0.5, color);
        let size = self.letters() * 0.85;
        let wide = self.text_width(text, size).ceil();
        let left = (place[0] - wide * 0.5).clamp(safe[0], (safe[0] + safe[2] - wide).max(safe[0]));
        let under = place[1] + side;
        let top = if under + size * 1.4 > safe[1] + safe[3] {
            place[1] - side - size * 1.4
        } else {
            under
        };
        self.write(text, [left, top, wide, size * 1.4], 0.0, size, color);
        inside
    }

    pub fn map(&mut self, side: f32, picture: Option<PictureId>, source: Rect, dots: &[Dot]) -> Rect {
        let area = self.space(side);
        let side = area[3].min(area[2]);
        let place = [area[0], area[1], side, side];
        let paint = self.look.paint;
        self.boxed(place, paint.widget, paint.edge, 1.0);
        if let Some(id) = picture {
            self.draw(&Picture {
                source,
                ..Picture::new(id, place)
            });
        }
        for dot in dots {
            let size = self.look.px(dot.size).max(2.0);
            let at = [0, 1].map(|axis| {
                let part = (dot.at[axis] - source[axis]) / source[axis + 2].max(f32::MIN_POSITIVE);
                place[axis] + (part.clamp(0.0, 1.0) * (side - size)).round()
            });
            self.tile([at[0], at[1], size, size], size * 0.5, dot.color);
        }
        self.rests_at(place);
        place
    }

    pub fn letters_board(
        &mut self,
        value: &mut String,
        rows: &[&str],
        most: usize,
        words: [&str; 3],
    ) -> bool {
        let mut done = false;
        for row in rows {
            let count = row.chars().count();
            let mut letters = row.chars();
            self.grid(count, count, |ui, _| {
                let Some(letter) = letters.next() else { return };
                let mut held = [0; 4];
                if ui.button(letter.encode_utf8(&mut held)) && value.chars().count() < most {
                    value.push(letter);
                }
            });
        }
        self.row(&[1.0, 2.0, 1.0], |ui, index| {
            if ui.button(words[index]) {
                match index {
                    0 => drop(value.pop()),
                    1 if value.chars().count() < most => value.push(' '),
                    1 => {}
                    _ => done = true,
                }
            }
        });
        done
    }
}
