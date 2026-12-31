use crate::memory::{Carried, NOTHING};
use crate::ui::{Role, Touch, Ui, holds};
use crate::{Picture, PictureId, Rect};
use std::fmt::Write;

const CARRY: f32 = 6.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Slot<'a> {
    pub picture: Option<PictureId>,
    pub count: u32,
    pub label: &'a str,
    pub chosen: bool,
    pub side: f32,
    pub wait: f32,
}

fn middle([left, top, width, height]: Rect, [wide, high]: [f32; 2]) -> Rect {
    [
        (left + (width - wide) * 0.5).round(),
        (top + (height - high) * 0.5).round(),
        wide,
        high,
    ]
}

impl Ui<'_> {
    pub fn picture(&mut self, id: PictureId, [width, height]: [f32; 2]) -> Rect {
        let area = self.space(height);
        let wide = self.look.px(width);
        let part = (area[2] / wide.max(1.0)).min(1.0);
        let place = middle(area, [(wide * part).round(), (area[3] * part).round()]);
        self.draw(&Picture::new(id, place));
        self.rests_at(place);
        place
    }

    pub fn picture_button(&mut self, name: &str, id: PictureId, text: &str) -> bool {
        let place = self.space(self.look.row);
        let own = self.id(name);
        let touch = self.touch(own, place);
        self.note(Role::Button, name, place, false, 0.0);
        self.body(own, place, touch);
        let [left, top, width, height] = self.inside(place);
        let side = self.look.px(self.look.row * 0.65).min(width);
        let color = self.text_color();
        if text.is_empty() {
            let mut picture = Picture::new(id, middle(place, [side; 2]));
            picture.tint[3] = color[3];
            self.draw(&picture);
        } else {
            let mut picture = Picture::new(id, middle([left, top, side, height], [side; 2]));
            picture.tint[3] = color[3];
            self.draw(&picture);
            let after = side + self.look.px(self.look.gap);
            let label = [left + after, top, (width - after).max(0.0), height];
            self.write(text, label, 0.0, self.letters(), color);
        }
        touch.clicked
    }

    pub fn slot(&mut self, name: &str, slot: &Slot<'_>) -> Touch {
        let side = if slot.side > 0.0 { slot.side } else { 64.0 };
        let area = self.space(side);
        let side = area[3].min(area[2]);
        let place = [area[0], area[1], side, side];
        let id = self.id(name);
        let touch = self.touch(id, place);
        self.note(Role::Slot, name, place, false, 0.0);
        self.body(id, place, touch);
        if let Some(picture) = slot.picture {
            let inner = (side * 0.8).round();
            self.draw(&Picture::new(picture, middle(place, [inner; 2])));
        }
        if slot.wait > 0.0 {
            let high = (side * slot.wait.min(1.0)).round();
            self.tile([place[0], place[1], side, high], 0.0, self.look.paint.shade);
            self.memory.unsettle();
        }
        if slot.chosen {
            self.boxed(place, [0; 4], self.look.paint.accent, 2.0);
        }
        let size = self.letters() * 0.8;
        let pad = self.look.px(4.0);
        let [left, top, ..] = place;
        let text = self.look.paint.text;
        let room = (side - pad * 2.0).max(0.0);
        if !slot.label.is_empty() {
            self.write(
                slot.label,
                [left + pad, top + pad * 0.5, room, size],
                0.0,
                size,
                text,
            );
        }
        if slot.count > 1 {
            let mut shown = std::mem::take(&mut self.memory.writing.number);
            shown.clear();
            let _ = write!(shown, "{}", slot.count);
            let under = [left + pad, top + side - size - pad, room, size];
            self.write(&shown, under, 1.0, size, text);
            self.memory.writing.number = shown;
        }
        touch
    }

    pub fn drag(&mut self, payload: u64, picture: Option<PictureId>) -> bool {
        let Some((id, _)) = self.last else { return false };
        let memory = &mut *self.memory;
        if memory.grabbed != Some(id) {
            return false;
        }
        let far = self.look.px(CARRY);
        let gone = self.input.pointer.is_some_and(|pointer| {
            let away = [0, 1].map(|axis| (pointer[axis] - memory.grabbed_at[axis]).abs());
            away[0].max(away[1]) > far
        });
        if memory.carried.is_none() && gone && self.input.down {
            memory.carried = Some(Carried { payload, picture });
        }
        memory.carried.is_some()
    }

    pub fn dropped(&mut self) -> Option<u64> {
        let (_, place) = self.last?;
        let carried = self.memory.carried.filter(|carried| carried.payload != NOTHING)?;
        let over = self.is_over(place);
        if over && self.input.down {
            self.boxed(place, [0; 4], self.look.paint.accent, 2.0);
        }
        (over && !self.input.down && self.enabled).then(|| {
            self.memory.carried = None;
            carried.payload
        })
    }

    pub(crate) fn show_carried(&mut self) {
        let (Some(carried), Some([x, y])) = (self.memory.carried, self.input.pointer) else {
            return;
        };
        self.memory.unsettle();
        if let Some(id) = carried
            .picture
            .filter(|_| holds([0.0, 0.0, self.size[0], self.size[1]], [x, y]))
        {
            let side = self.look.px(48.0);
            let mut picture = Picture::new(id, [x - side * 0.5, y - side * 0.5, side, side]);
            picture.tint[3] = 210;
            self.pen.clip(None);
            self.pen.picture(&picture);
        }
    }

    pub fn bars(&mut self, values: &[f32], most: f32, height: f32) {
        let [left, top, width, tall] = self.space(height);
        let paint = self.look.paint;
        self.tile([left, top, width, tall], 0.0, paint.widget);
        let own = width / values.len().max(1) as f32;
        for (index, value) in values.iter().enumerate() {
            let high = tall * (value / most.max(f32::MIN_POSITIVE)).clamp(0.0, 1.0);
            let start = (left + own * index as f32).round();
            let end = (left + own * (index + 1) as f32).round();
            let wide = (end - start - if own > 3.0 { 1.0 } else { 0.0 }).max(1.0);
            self.tile([start, top + tall - high, wide, high], 0.0, paint.accent);
        }
        self.rests_at([left, top, width, tall]);
    }
}
