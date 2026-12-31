use crate::Rect;
use crate::look::faded;
use crate::memory::mark;
use crate::panels::BAR;
use crate::ui::{Ui, common, holds};

const FAR: f32 = 8.0;

#[derive(Clone, Copy)]
pub(crate) struct Slip {
    id: u64,
    start: f32,
    last: f32,
    active: bool,
}

impl Ui<'_> {
    pub fn sideways(&mut self, name: &str, height: f32, width: f32, fill: impl FnOnce(&mut Ui<'_>)) {
        let id = mark(self.flow.parent, (name, "sideways"));
        let area = self.space(height);
        let [left, top, room, tall] = area;
        let bar = self.look.px(BAR);
        let most = (self.look.px(width) - room).max(0.0);
        let frame = self.memory.frame;
        let [mut offset, _] = *self.memory.scrolls.get(id, frame);
        let before = offset;
        if self.input.shift && self.is_over(area) {
            offset -= self.input.scroll * self.look.px(self.look.row) * 2.0;
        }
        offset += self.slip(id, area);
        if self.memory.by_keys
            && let Some(focus) = self.memory.focus
            && let mut spots = self.memory.shown.iter()
            && let Some(spot) = spots.find(|spot| spot.id == focus && spot.side == Some(id))
        {
            offset += (spot.place[0] + spot.place[2] - left - room).max(0.0);
            offset -= (left - spot.place[0]).max(0.0);
        }
        if most > 0.0 {
            let grip = (room * room / (room + most)).max(bar * 4.0).min(room);
            let track = (room - grip).max(1.0);
            let bar_id = mark(id, "bar");
            let near = [left, top + tall - bar * 2.0, room, bar * 2.0];
            if self.grip(bar_id, near).is_some()
                && let Some([x, _]) = self.input.pointer
            {
                offset = (x - left - grip * 0.5) / track * most;
            }
            let paint = self.look.paint;
            let held = self.memory.grabbed == Some(bar_id);
            let color = if held {
                paint.accent
            } else {
                faded(paint.faint, 0.6)
            };
            let along = track * (offset / most).clamp(0.0, 1.0);
            self.tile([left + along, top + tall - bar, grip, bar], bar * 0.5, color);
        }
        let offset = offset.clamp(0.0, most).round();
        if offset != before {
            self.memory.unsettle();
        }
        *self.memory.scrolls.get(id, frame) = [offset, most];
        let flow = self.flow;
        let clip = common(area, flow.clip);
        self.pen.clip(Some(clip));
        self.flow.clip = clip;
        self.flow.side = Some(id);
        (self.flow.left, self.flow.y) = (left - offset, top);
        self.flow.width = room + most;
        self.flow.bottom = top + tall - if most > 0.0 { bar * 2.0 } else { 0.0 };
        fill(self);
        self.flow = flow;
        self.restore_clip();
    }

    fn slip(&mut self, id: u64, area: Rect) -> f32 {
        let Some(pointer) = self
            .input
            .pointer
            .filter(|_| self.input.finger && self.input.down)
        else {
            if self.memory.slip.is_some_and(|slip| slip.id == id) {
                self.memory.slip = None;
            }
            return 0.0;
        };
        if self.memory.fresh && self.is_over(area) && holds(area, pointer) {
            self.memory.slip = Some(Slip {
                id,
                start: pointer[0],
                last: pointer[0],
                active: false,
            });
        }
        let far = self.look.px(FAR);
        let rolls = self.memory.swipe.is_some_and(|swipe| swipe.active);
        let Some(slip) = self.memory.slip.as_mut().filter(|slip| slip.id == id && !rolls) else {
            return 0.0;
        };
        if !slip.active && (pointer[0] - slip.start).abs() > far {
            slip.active = true;
            self.memory.grabbed = None;
        }
        if !slip.active {
            return 0.0;
        }
        let before = std::mem::replace(&mut slip.last, pointer[0]);
        before - pointer[0]
    }
}
