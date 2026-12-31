use crate::Cursor;
use crate::Rect;
use crate::memory::mark;
use crate::ui::{Role, Ui};
use thrust_text::Align;

const MOST_PARTS: usize = 16;
const NUDGE: f32 = 0.02;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Share(f32),
    Fixed(f32),
}

impl Ui<'_> {
    pub fn row(&mut self, parts: &[f32], fill: impl FnMut(&mut Ui<'_>, usize)) {
        self.cells(parts.len(), |index| Part::Share(parts[index]), fill);
    }

    pub fn columns(&mut self, parts: &[Part], fill: impl FnMut(&mut Ui<'_>, usize)) {
        self.cells(parts.len(), |index| parts[index], fill);
    }

    fn cells(
        &mut self,
        count: usize,
        part: impl Fn(usize) -> Part,
        mut fill: impl FnMut(&mut Ui<'_>, usize),
    ) {
        debug_assert!(count <= MOST_PARTS);
        let gap = self.look.px(self.look.gap);
        let (mut fixed, mut shares) = (gap * (count.max(1) - 1) as f32, 0.0);
        for index in 0..count {
            match part(index) {
                Part::Share(share) => shares += share,
                Part::Fixed(width) => fixed += self.look.px(width),
            }
        }
        let before = self.flow;
        let room = (before.width - fixed).max(0.0) / if shares > 0.0 { shares } else { 1.0 };
        let (mut x, mut bottom) = (before.left, before.y);
        for index in 0..count {
            let own = match part(index) {
                Part::Share(share) => room * share,
                Part::Fixed(width) => self.look.px(width),
            };
            (self.flow.left, self.flow.width, self.flow.y) = (x.round(), own.round(), before.y);
            fill(self, index);
            bottom = bottom.max(self.flow.y);
            x += own + gap;
        }
        (self.flow.left, self.flow.width, self.flow.y) = (before.left, before.width, bottom);
    }

    pub fn rows(&mut self, height: f32, parts: &[Part], mut fill: impl FnMut(&mut Ui<'_>, usize)) {
        let height = if height > 0.0 { height } else { self.rest() };
        let gap = self.look.px(self.look.gap);
        let [_, top, _, tall] = self.space(height);
        let (mut fixed, mut shares) = (gap * (parts.len().max(1) - 1) as f32, 0.0);
        for part in parts {
            match part {
                Part::Share(share) => shares += share,
                Part::Fixed(height) => fixed += self.look.px(*height),
            }
        }
        let room = (tall - fixed).max(0.0) / if shares > 0.0 { shares } else { 1.0 };
        let (before, mut y) = (self.flow, top);
        for (index, part) in parts.iter().enumerate() {
            let own = match part {
                Part::Share(share) => room * share,
                Part::Fixed(height) => self.look.px(*height),
            };
            (self.flow.y, self.flow.bottom) = (y.round(), (y + own).round());
            fill(self, index);
            y += own + gap;
        }
        self.flow = before;
    }

    pub fn grid(&mut self, count: usize, columns: usize, mut fill: impl FnMut(&mut Ui<'_>, usize)) {
        let columns = columns.max(1);
        let gap = self.look.px(self.look.gap);
        let before = self.flow;
        let own = (before.width - gap * (columns - 1) as f32) / columns as f32;
        self.cards(count, columns, [own, gap], &mut fill);
    }

    pub fn tiles(&mut self, count: usize, width: f32, mut fill: impl FnMut(&mut Ui<'_>, usize)) {
        let gap = self.look.px(self.look.gap);
        let own = self.look.px(width).min(self.flow.width).max(1.0);
        let columns = ((self.flow.width + gap) / (own + gap)).floor().max(1.0) as usize;
        self.cards(count, columns, [own, gap], &mut fill);
    }

    fn cards(
        &mut self,
        count: usize,
        columns: usize,
        [own, gap]: [f32; 2],
        fill: &mut dyn FnMut(&mut Ui<'_>, usize),
    ) {
        let before = self.flow;
        let (mut top, mut bottom) = (before.y, before.y);
        for index in 0..count {
            let column = index % columns;
            if column == 0 {
                top = bottom;
            }
            self.flow.left = (before.left + (own + gap) * column as f32).round();
            (self.flow.width, self.flow.y) = (own.round(), top);
            self.flow.parent = mark(before.parent, (index, "cell"));
            fill(self, index);
            bottom = bottom.max(self.flow.y);
        }
        self.flow = before;
        self.flow.y = bottom;
    }

    pub fn aligned(&mut self, width: f32, align: Align, fill: impl FnOnce(&mut Ui<'_>)) {
        let before = self.flow;
        let own = self.look.px(width).min(before.width);
        self.flow.left = (before.left + (before.width - own) * align.share(false)).round();
        self.flow.width = own;
        fill(self);
        (self.flow.left, self.flow.width) = (before.left, before.width);
    }

    pub fn list(
        &mut self,
        name: &str,
        height: f32,
        [count, row]: [usize; 2],
        mut fill: impl FnMut(&mut Ui<'_>, usize),
    ) {
        self.scroll(name, height, |ui| {
            let gap = ui.look.px(ui.look.gap);
            let step = ui.look.px(row as f32) + gap;
            let (start, parent) = (ui.flow.y, ui.flow.parent);
            let [_, top, _, tall] = ui.flow.clip;
            let first = ((top - start) / step).floor().max(1.0) as usize - 1;
            let last = ((top + tall - start) / step).ceil().max(0.0) as usize + 1;
            for index in first..last.min(count) {
                ui.flow.y = start + step * index as f32;
                ui.flow.parent = mark(parent, (index, "row"));
                fill(ui, index);
            }
            ui.flow.parent = parent;
            ui.flow.y = start + step * count as f32;
        });
    }

    pub fn fold(&mut self, name: &str, fill: impl FnOnce(&mut Ui<'_>)) -> bool {
        let place = self.space(self.look.row);
        let id = self.id(name);
        let touch = self.touch(id, place);
        self.note(Role::Button, name, place, false, 0.0);
        let frame = self.memory.frame;
        let open = self.memory.opened.hold(mark(id, "open"), frame);
        *open ^= touch.clicked;
        let open = *open;
        self.body(id, place, touch);
        let [left, top, width, height] = self.inside(place);
        let color = self.text_color();
        let sign = self.letters();
        let mark = if open { "−" } else { "+" };
        self.write(mark, [left, top, sign, height], 0.5, sign, self.look.paint.accent);
        let after = sign * 1.6;
        let label = [left + after, top, (width - after).max(0.0), height];
        self.write(name, label, 0.0, sign, color);
        if open {
            let before = self.flow;
            let inset = self.look.px(self.look.gap * 2.0);
            self.flow.left += inset;
            self.flow.width -= inset;
            fill(self);
            (self.flow.left, self.flow.width) = (before.left, before.width);
        }
        open
    }

    pub fn split(
        &mut self,
        name: &str,
        share: &mut f32,
        height: f32,
        mut fill: impl FnMut(&mut Ui<'_>, usize),
    ) {
        let id = mark(self.flow.parent, (name, "split"));
        let [left, top, width, tall] = self.space(height);
        let bar = self.look.px(self.look.gap);
        let at = (width * *share).round();
        let grip: Rect = [left + at - bar * 0.5, top, bar, tall];
        let lit = self.divide(id, grip, share, [left, width, 0.0]);
        let paint = self.look.paint;
        let color = if lit { paint.accent } else { paint.edge };
        let thin = self.look.px(2.0).max(1.0);
        self.tile([left + at - thin * 0.5, top, thin, tall], 0.0, color);
        let sides = [(left, at - bar), (left + at + bar, width - at - bar)];
        for (index, (start, own)) in sides.into_iter().enumerate() {
            let area = [start, top, own.max(0.0), tall];
            self.view(mark(id, index), area, false, |ui| fill(ui, index));
        }
    }

    pub fn split_down(
        &mut self,
        name: &str,
        share: &mut f32,
        height: f32,
        mut fill: impl FnMut(&mut Ui<'_>, usize),
    ) {
        let id = mark(self.flow.parent, (name, "split"));
        let [left, top, width, tall] = self.space(height);
        let bar = self.look.px(self.look.gap);
        let at = (tall * *share).round();
        let grip: Rect = [left, top + at - bar * 0.5, width, bar];
        let lit = self.divide(id, grip, share, [top, tall, 1.0]);
        let paint = self.look.paint;
        let color = if lit { paint.accent } else { paint.edge };
        let thin = self.look.px(2.0).max(1.0);
        self.tile([left, top + at - thin * 0.5, width, thin], 0.0, color);
        for (index, (start, own)) in [(top, at - bar), (top + at + bar, tall - at - bar)]
            .into_iter()
            .enumerate()
        {
            let area = [left, start, width, own.max(0.0)];
            self.view(mark(id, index), area, false, |ui| fill(ui, index));
        }
    }

    fn divide(&mut self, id: u64, grip: Rect, share: &mut f32, [start, room, down]: [f32; 3]) -> bool {
        let axis = usize::from(down > 0.0);
        let touch = self.sense(id, grip, axis == 0);
        self.point_with(touch, [Cursor::Wide, Cursor::High][axis]);
        self.last = None;
        let before = *share;
        if self.grip(id, grip).is_some()
            && let Some(pointer) = self.input.pointer
            && !touch.pressed
        {
            *share = (pointer[axis] - start) / room.max(1.0);
        }
        if touch.focused {
            *share += self.input.step[0] as f32 * NUDGE;
        }
        *share = share.clamp(0.1, 0.9);
        if *share != before {
            self.memory.unsettle();
        }
        touch.hovered || touch.held || touch.focused
    }
}
