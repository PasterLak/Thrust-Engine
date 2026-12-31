use crate::panels::{Panel, Place};
use crate::ui::{Role, Ui};
use crate::{Rect, Tile, look::faded};

const TIP_WAIT: f32 = 0.5;
const TIP_WIDTH: f32 = 480.0;
const MOST_HIGH: f32 = 440.0;

#[derive(Default)]
pub(crate) struct List {
    owner: u64,
    near: Rect,
    names: Vec<String>,
    count: usize,
    chosen: Option<usize>,
    open: bool,
    fresh: bool,
    pub alive: bool,
    picked: Option<(u64, usize)>,
}

impl Ui<'_> {
    pub(crate) fn offer(&mut self, owner: u64, near: Rect, names: &[impl AsRef<str>], chosen: Option<usize>) {
        let list = &mut self.memory.list;
        list.names
            .resize_with(list.names.len().max(names.len()), String::new);
        for (kept, name) in list.names.iter_mut().zip(names) {
            kept.clear();
            kept.push_str(name.as_ref());
        }
        (list.owner, list.near, list.count, list.chosen) = (owner, near, names.len(), chosen);
        (list.open, list.fresh, list.picked) = (!names.is_empty(), true, None);
        self.memory.unsettle();
    }

    pub(crate) fn picked(&mut self, owner: u64) -> Option<usize> {
        let list = &mut self.memory.list;
        list.alive |= list.owner == owner;
        let picked = list.picked.filter(|(id, _)| *id == owner)?;
        list.picked = None;
        Some(picked.1)
    }

    pub(crate) fn show_list(&mut self) {
        let mut list = std::mem::take(&mut self.memory.list);
        list.picked = None;
        list.open &= list.alive;
        if list.open {
            self.enabled = true;
            self.raise();
            let mut taken = None;
            let widest = list.names[..list.count].iter().fold(0.0_f32, |wide, name| {
                let size = self.letters();
                wide.max(self.text_width(name, size))
            });
            let scale = self.look.scale;
            let panel = Panel {
                place: Place::Near(list.near),
                width: (widest / scale + 60.0).max(list.near[2] / scale).max(140.0),
                most: Some(MOST_HIGH),
                ..Panel::default()
            };
            let look = self.look;
            (self.look.margin, self.look.gap) = (6.0, 3.0);
            self.panel_with("list of choices", &panel, |ui| {
                for index in 0..list.count {
                    let name = &list.names[index];
                    let place = ui.space(ui.look.row * 0.85);
                    let id = ui.id((index, "choice"));
                    let touch = ui.touch(id, place);
                    ui.note(Role::Button, name, place, false, 0.0);
                    let chosen = list.chosen == Some(index);
                    if list.fresh && (chosen || list.chosen.is_none() && index == 0) {
                        ui.memory.wanted = Some(id);
                    }
                    ui.body(id, place, touch);
                    let paint = ui.look.paint;
                    let color = if chosen { paint.accent } else { paint.text };
                    ui.write(name, ui.inside(place), 0.0, ui.letters(), color);
                    if touch.clicked {
                        taken = Some(index);
                    }
                }
            });
            self.look = look;
            if let Some(index) = taken {
                list.picked = Some((list.owner, index));
            }
            if taken.is_some() || self.back() || self.pressed_outside() {
                list.open = false;
            }
            if list.fresh || !list.open {
                self.memory.unsettle();
            }
            list.fresh = false;
        }
        self.memory.list = list;
    }

    pub(crate) fn show_tip(&mut self) {
        let Some(near) = self.memory.tip_near else { return };
        if self.memory.hover_time <= TIP_WAIT || self.memory.list.open {
            return;
        }
        let text = std::mem::take(&mut self.memory.tip);
        let letters = self.look.px(self.look.letters * 0.85);
        let pad = self.look.px(8.0);
        let size = self.size;
        let room = self.look.px(TIP_WIDTH).min(size[0] - pad * 2.0);
        let (step, frame) = (letters * 1.3, self.memory.frame);
        let texts = &mut self.memory.texts;
        let count = texts.rows(self.pen, &text, letters, room, frame).len();
        let mut width = 0.0_f32;
        for index in 0..count {
            let row = texts.rows(self.pen, &text, letters, room, frame)[index];
            let line = &text[row.start as usize..row.end as usize];
            width = width.max(texts.width(self.pen, line, letters, frame) + pad * 2.0);
        }
        let height = step * count as f32 + pad;
        let left = near[0].min(size[0] - width).max(0.0);
        let under = near[1] + near[3] + pad * 0.5;
        let above = (near[1] - height - pad * 0.5).max(0.0);
        let top = if under + height > size[1] { above } else { under };
        self.pen.clip(None);
        self.pen.tile(&Tile {
            place: [left, top, width, height],
            radius: self.look.px(self.look.radius * 0.6),
            border: self.look.px(1.0),
            color: faded(self.look.paint.panel, 1.08),
            edge: self.look.paint.edge,
        });
        for index in 0..count {
            let texts = &mut self.memory.texts;
            let row = texts.rows(self.pen, &text, letters, room, frame)[index];
            let line = &text[row.start as usize..row.end as usize];
            let wide = texts.width(self.pen, line, letters, frame);
            let spare = if row.from_right {
                width - pad * 2.0 - wide
            } else {
                0.0
            };
            let baseline = top + pad * 0.5 + letters + step * index as f32;
            let color = self.look.paint.text;
            self.pen
                .text(line, [left + pad + spare, baseline], letters, color);
        }
        self.memory.tip = text;
    }
}
