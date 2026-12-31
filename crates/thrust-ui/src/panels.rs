use crate::memory::{View, mark};
use crate::ui::{Flow, Role, Ui, common};
use crate::{Cursor, Rect, look::faded};

const SCROLL_ROWS: f32 = 1.5;
pub(crate) const BAR: f32 = 6.0;
const CORNER: f32 = 18.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Place {
    #[default]
    Middle,
    TopLeft,
    Top,
    TopRight,
    Left,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
    At([f32; 2]),
    Near(Rect),
    Beside(Rect),
    Whole,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panel {
    pub place: Place,
    pub width: f32,
    pub height: Option<f32>,
    pub most: Option<f32>,
    pub bare: bool,
    pub passive: bool,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            place: Place::Middle,
            width: 480.0,
            height: None,
            most: None,
            bare: false,
            passive: false,
        }
    }
}

fn beside(start: f32, side: f32, size: f32, [low, high]: [f32; 2], gap: f32) -> f32 {
    let (after, before) = (start + side + gap, start - gap - size);
    let room_after = high - after;
    if room_after >= size || room_after >= start - gap - low {
        after
    } else {
        before
    }
}

pub(crate) fn arrange(place: Place, [width, height]: [f32; 2], safe: Rect, margin: f32) -> [f32; 2] {
    let [x, y, wide, tall] = safe;
    let middle = [x + (wide - width) * 0.5, y + (tall - height) * 0.5];
    let (left, top) = (x + margin, y + margin);
    let (right, bottom) = (x + wide - width - margin, y + tall - height - margin);
    let gap = margin * 0.25;
    let [left, top] = match place {
        Place::Middle => middle,
        Place::TopLeft => [left, top],
        Place::Top => [middle[0], top],
        Place::TopRight => [right, top],
        Place::Left => [left, middle[1]],
        Place::Right => [right, middle[1]],
        Place::BottomLeft => [left, bottom],
        Place::Bottom => [middle[0], bottom],
        Place::BottomRight => [right, bottom],
        Place::At(corner) => corner,
        Place::Near(near) => [near[0], beside(near[1], near[3], height, [y, y + tall], gap)],
        Place::Beside(near) => [beside(near[0], near[2], width, [x, x + wide], gap), near[1]],
        Place::Whole => [x, y],
    };
    [
        left.min(x + wide - width).max(x).round(),
        top.min(y + tall - height).max(y).round(),
    ]
}

impl Ui<'_> {
    pub fn panel(&mut self, name: &str, place: Place, width: f32, fill: impl FnOnce(&mut Ui<'_>)) {
        let panel = Panel {
            place,
            width,
            ..Panel::default()
        };
        self.panel_with(name, &panel, fill);
    }

    pub fn hud(&mut self, name: &str, place: Place, width: f32, fill: impl FnOnce(&mut Ui<'_>)) {
        let panel = Panel {
            place,
            width,
            bare: true,
            passive: true,
            ..Panel::default()
        };
        self.panel_with(name, &panel, fill);
    }

    pub fn panel_with(&mut self, name: &str, panel: &Panel, fill: impl FnOnce(&mut Ui<'_>)) {
        let id = mark(self.flow.parent, (name, "panel"));
        let safe = self.look.safe(self.size);
        let whole = panel.place == Place::Whole;
        let margin = self.look.px(self.look.margin);
        let pad = if panel.bare { 0.0 } else { margin };
        let measured = *self.memory.heights.get(id, self.memory.frame);
        let fixed = panel.height.map(|height| self.look.px(height));
        let fixed = if whole { Some(safe[3]) } else { fixed };
        let known = fixed.is_some() || measured > 0.0;
        let most = panel.most.map_or(safe[3], |most| self.look.px(most).min(safe[3]));
        let width = if whole {
            safe[2]
        } else {
            self.look.px(panel.width).min(safe[2])
        };
        let height = fixed.unwrap_or(measured + pad * 2.0).min(most);
        let [left, top] = arrange(panel.place, [width, height], safe, margin);
        let full = [left, top, width, height];
        if !panel.passive {
            self.layer(id, full);
        }
        if known && !panel.bare {
            self.panel_back(full);
        }
        if !known {
            self.memory.unsettle();
        }
        if known && !panel.passive {
            self.note(Role::Panel, name, full, false, 0.0);
        }
        let before = self.flow;
        let clip = if known { before.clip } else { [0.0; 4] };
        self.flow = Flow {
            parent: id,
            layer: if panel.passive { before.layer } else { id },
            scroll: None,
            side: None,
            clip,
            left: left + pad,
            y: top + pad,
            width: (width - pad * 2.0).max(0.0),
            bottom: top + height - pad,
        };
        let room = height - pad * 2.0;
        let content = if known && measured > room + 0.5 {
            let area = [left + pad, top + pad, self.flow.width, room.max(0.0)];
            self.view(mark(id, "whole"), area, false, fill)
        } else {
            fill(self);
            self.flow.y - self.look.px(self.look.gap) - top - pad
        };
        self.flow = before;
        let height = self.memory.heights.get(id, self.memory.frame);
        if *height != content {
            *height = content;
            self.memory.unsettle();
        }
    }

    fn panel_back(&mut self, full: Rect) {
        match self.look.skin.panel {
            Some(nine) => self.nine(&nine, full, 1.0),
            None => {
                let paint = self.look.paint;
                self.boxed(full, paint.panel, paint.edge, 1.0);
            }
        }
    }

    pub fn window(
        &mut self,
        name: &str,
        start: [f32; 2],
        width: f32,
        fill: impl FnOnce(&mut Ui<'_>),
    ) -> bool {
        self.window_of(name, start, [width, 0.0], None, fill)
    }

    pub fn stretched(
        &mut self,
        name: &str,
        start: [f32; 2],
        size: [f32; 2],
        least: [f32; 2],
        fill: impl FnOnce(&mut Ui<'_>),
    ) -> bool {
        self.window_of(name, start, size, Some(least), fill)
    }

    fn stretch(&mut self, id: u64, [left, top]: [f32; 2], size: [f32; 2], least: [f32; 2]) {
        let side = self.look.px(CORNER);
        let full = size.map(|side| self.look.px(side));
        let corner = [left + full[0] - side, top + full[1] - side, side, side];
        let own = mark(id, "corner");
        let held = self.grip(own, corner);
        let lit = held.is_some() || self.is_over(corner);
        let paint = self.look.paint;
        let ink = if lit { paint.accent } else { paint.faint };
        if lit {
            self.memory.cursor = Cursor::Wide;
        }
        for part in 1..4_u8 {
            let step = side * 0.2 * f32::from(part);
            let dot = self.look.px(2.0).max(1.0);
            let end = [left + full[0] - side * 0.2, top + full[1] - side * 0.2];
            for back in 0..part {
                let across = side * 0.2 * f32::from(back);
                self.tile([end[0] - across, end[1] - step + across, dot, dot], 0.0, ink);
            }
        }
        if let Some(by) = held {
            let safe = self.look.safe(self.size);
            let scale = self.look.scale;
            let room = [safe[0] + safe[2] - left, safe[1] + safe[3] - top].map(|room| room / scale);
            let kept = self.memory.sized.hold(id, self.memory.frame);
            for axis in 0..2 {
                let wanted = (size[axis] + by[axis] / scale).min(room[axis]);
                kept[axis] = wanted.max(least[axis]);
            }
            self.memory.unsettle();
        }
    }

    fn window_of(
        &mut self,
        name: &str,
        start: [f32; 2],
        size: [f32; 2],
        least: Option<[f32; 2]>,
        fill: impl FnOnce(&mut Ui<'_>),
    ) -> bool {
        let id = mark(self.flow.parent, (name, "window"));
        let frame = self.memory.frame;
        let kept = least.map(|_| *self.memory.sized.hold(id, frame));
        let size = kept.filter(|kept| kept[0] > 0.0).unwrap_or(size);
        let moved = *self.memory.moved.hold(id, frame);
        let start = [0, 1].map(|axis| self.look.px(start[axis] + moved[axis]));
        let mut closed = false;
        self.apart(id, |ui| {
            let panel = Panel {
                place: Place::At(start),
                width: size[0],
                height: least.map(|_| size[1]),
                ..Panel::default()
            };
            ui.panel_with(name, &panel, |ui| {
                if let Some(least) = least {
                    ui.stretch(id, start, size, least);
                }
                let bar = ui.space(ui.look.row * 0.8);
                let close = [bar[0] + bar[2] - bar[3], bar[1], bar[3], bar[3]];
                let grip = [bar[0], bar[1], bar[2] - bar[3], bar[3]];
                let held = ui.grip(mark(id, "bar"), grip);
                if let Some([x, y]) = held {
                    ui.memory.cursor = Cursor::Move;
                    let scale = ui.look.scale;
                    let safe = ui.look.safe(ui.size);
                    let slack = ui.look.px(ui.look.margin);
                    let moved = ui.memory.moved.hold(id, frame);
                    for (axis, by) in [x, y].into_iter().enumerate() {
                        let low = safe[axis];
                        let high = (low + safe[axis + 2] - slack * 4.0).max(low);
                        let wanted = (start[axis] + by).clamp(low, high);
                        moved[axis] += (wanted - start[axis]) / scale;
                    }
                    ui.memory.unsettle();
                }
                let text = ui.look.paint.text;
                ui.write(name, grip, 0.0, ui.letters() * 1.1, text);
                let id = ui.id("close window");
                let touch = ui.touch(id, close);
                ui.note(Role::Button, "close window", close, false, 0.0);
                ui.body(id, close, touch);
                ui.write("×", close, 0.5, ui.letters() * 1.2, text);
                closed = touch.clicked;
                if least.is_none() {
                    return fill(ui);
                }
                let top = ui.flow.y;
                let body = [ui.flow.left, top, ui.flow.width, (ui.flow.bottom - top).max(0.0)];
                ui.view(mark(id, "body"), body, false, fill);
                ui.flow.y = ui.flow.bottom + ui.look.px(ui.look.gap);
            })
        });
        closed
    }

    pub(crate) fn grip(&mut self, id: u64, place: Rect) -> Option<[f32; 2]> {
        let pointer = self.input.pointer?;
        let memory = &mut *self.memory;
        if memory.grabbed == Some(id) {
            let from = std::mem::replace(&mut memory.grabbed_at, pointer);
            return Some([pointer[0] - from[0], pointer[1] - from[1]]);
        }
        if self.memory.fresh && self.memory.grabbed.is_none() && self.enabled && self.is_over(place) {
            (self.memory.grabbed, self.memory.grabbed_at) = (Some(id), pointer);
            self.memory.swipe = None;
            return Some([0.0; 2]);
        }
        None
    }

    pub fn scroll(&mut self, name: &str, height: f32, fill: impl FnOnce(&mut Ui<'_>)) {
        let id = mark(self.flow.parent, (name, "scroll"));
        let area = self.space(height);
        self.view(id, area, false, fill);
    }

    pub fn journal(&mut self, name: &str, height: f32, fill: impl FnOnce(&mut Ui<'_>)) {
        let id = mark(self.flow.parent, (name, "scroll"));
        let area = self.space(height);
        self.view(id, area, true, fill);
    }

    pub(crate) fn view(&mut self, id: u64, area: Rect, follows: bool, fill: impl FnOnce(&mut Ui<'_>)) -> f32 {
        let [left, top, width, height] = area;
        let frame = self.memory.frame;
        let content = *self.memory.heights.get(id, frame);
        let most = (content - height).max(0.0);
        let bar = self.look.px(BAR);
        let [mut offset, end] = *self.memory.scrolls.get(id, frame);
        if follows && offset >= end - 1.0 {
            offset = most;
        }
        let pushed = self.memory.pushes(id, self.input);
        if self.memory.wheel == Some(id) && self.on_top() && self.input.scroll != 0.0 && !self.input.shift {
            offset -= self.input.scroll * self.look.px(self.look.row) * SCROLL_ROWS;
        }
        offset += pushed;
        let mut followed = self.memory.followed.iter();
        if let Some((_, spot)) = followed.find(|(view, _)| *view == id) {
            let margin = self.look.px(self.look.gap);
            offset += (spot[1] + spot[3] + margin - top - height).max(0.0);
            offset -= (top + margin - spot[1]).max(0.0);
        }
        if most > 0.0 {
            offset = self.drag_bar(id, area, content, offset);
        }
        let offset = offset.clamp(0.0, most).round();
        self.memory.views.push(View {
            id,
            layer: self.flow.layer,
            place: common(area, self.flow.clip),
            area,
            parent: self.flow.scroll,
            offset,
            most,
        });
        if std::mem::replace(self.memory.scrolls.get(id, frame), [offset, most])[0] != offset {
            self.memory.unsettle();
        }
        let before = self.flow;
        let clip = common(area, before.clip);
        self.pen.clip(Some(clip));
        self.flow = Flow {
            scroll: Some(id),
            clip,
            left,
            y: top - offset,
            width: if most > 0.0 { width - bar * 2.0 } else { width },
            bottom: top + height,
            ..before
        };
        fill(self);
        let content = self.flow.y + offset - top - self.look.px(self.look.gap);
        self.flow = before;
        self.restore_clip();
        let known = self.memory.heights.get(id, frame);
        if *known != content {
            *known = content;
            self.memory.unsettle();
        }
        content
    }

    fn drag_bar(&mut self, id: u64, [left, top, width, height]: Rect, content: f32, offset: f32) -> f32 {
        let bar = self.look.px(BAR);
        let grip = (height * height / content).max(bar * 4.0).min(height);
        let track = (height - grip).max(1.0);
        let most = content - height;
        let mut offset = offset;
        let bar_id = mark(id, "bar");
        let near = [left + width - bar * 2.0, top, bar * 2.0, height];
        if self.grip(bar_id, near).is_some()
            && let Some([_, y]) = self.input.pointer
        {
            offset = (y - top - grip * 0.5) / track * most;
        }
        let paint = self.look.paint;
        let color = if self.memory.grabbed == Some(bar_id) {
            paint.accent
        } else {
            faded(paint.faint, 0.6)
        };
        let down = track * (offset / most).clamp(0.0, 1.0);
        self.tile([left + width - bar, top + down, bar, grip], bar * 0.5, color);
        offset
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panel_near_something_turns_to_the_side_with_room() {
        let safe = [0.0, 0.0, 800.0, 600.0];
        let size = [200.0, 300.0];
        let near = |place: Rect| arrange(Place::Near(place), size, safe, 20.0);
        assert_eq!(near([10.0, 100.0, 50.0, 40.0]), [10.0, 145.0]);
        assert_eq!(near([10.0, 500.0, 50.0, 40.0]), [10.0, 195.0]);
        assert_eq!(near([700.0, 100.0, 50.0, 40.0]), [600.0, 145.0]);
        let beside = arrange(Place::Beside([700.0, 100.0, 50.0, 40.0]), size, safe, 20.0);
        assert_eq!(beside, [495.0, 100.0]);
    }
}
