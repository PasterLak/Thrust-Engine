use crate::look::faded;
use crate::memory::{EVERYTHING, Layer, Memory, Spot, mark};
use crate::{Color, Cursor, Look, Nine, Pen, Picture, Rect, Tile, UiInput};
use std::hash::Hash;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Text,
    Button,
    Toggle,
    Slider,
    Choice,
    Tab,
    Field,
    Slot,
    Panel,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub role: Role,
    pub name: String,
    pub place: Rect,
    pub shown: Rect,
    pub level: u32,
    pub enabled: bool,
    pub scrolled: bool,
    pub cut: bool,
    pub letters: f32,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Touch {
    pub hovered: bool,
    pub focused: bool,
    pub pressed: bool,
    pub held: bool,
    pub clicked: bool,
    pub twice: bool,
    pub second: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct Flow {
    pub parent: u64,
    pub layer: u64,
    pub scroll: Option<u64>,
    pub side: Option<u64>,
    pub clip: Rect,
    pub left: f32,
    pub y: f32,
    pub width: f32,
    pub bottom: f32,
}

pub struct Ui<'a> {
    pub(crate) memory: &'a mut Memory,
    pub(crate) pen: &'a mut dyn Pen,
    pub(crate) look: Look,
    pub(crate) input: &'a UiInput,
    pub(crate) size: [f32; 2],
    pub(crate) flow: Flow,
    pub(crate) enabled: bool,
    pub(crate) last: Option<(u64, Rect)>,
    pub(crate) key: Option<u64>,
    pub(crate) part: f32,
    pub(crate) asleep: bool,
}

pub(crate) fn holds([left, top, width, height]: Rect, [x, y]: [f32; 2]) -> bool {
    x >= left && y >= top && x < left + width && y < top + height
}

pub(crate) fn common(a: Rect, b: Rect) -> Rect {
    let start = [a[0].max(b[0]), a[1].max(b[1])];
    let end = [(a[0] + a[2]).min(b[0] + b[2]), (a[1] + a[3]).min(b[1] + b[3])];
    [
        start[0],
        start[1],
        (end[0] - start[0]).max(0.0),
        (end[1] - start[1]).max(0.0),
    ]
}

impl<'a> Ui<'a> {
    pub(crate) fn new(
        memory: &'a mut Memory,
        pen: &'a mut dyn Pen,
        look: &Look,
        input: &'a UiInput,
        size: [f32; 2],
    ) -> Self {
        let [left, y, width, height] = look.safe(size);
        Self {
            memory,
            pen,
            look: *look,
            input,
            size,
            flow: Flow {
                parent: 0,
                layer: 0,
                scroll: None,
                side: None,
                clip: [0.0, 0.0, size[0], size[1]],
                left,
                y,
                width,
                bottom: y + height,
            },
            enabled: true,
            last: None,
            key: None,
            part: 1.0,
            asleep: false,
        }
    }

    pub fn look(&self) -> &Look {
        &self.look
    }

    pub fn size(&self) -> [f32; 2] {
        self.size
    }

    pub fn width(&self) -> f32 {
        self.flow.width
    }

    pub fn rest(&self) -> f32 {
        (self.flow.bottom - self.flow.y).max(0.0) / self.look.scale
    }

    pub fn pen(&mut self) -> &mut dyn Pen {
        self.pen
    }

    pub fn input(&self) -> &UiInput {
        self.input
    }

    pub(crate) fn on_top(&self) -> bool {
        self.memory.level == self.memory.top_level
    }

    pub fn back(&mut self) -> bool {
        let editing = self.memory.writing.id.is_some() || self.memory.writing.left.is_some();
        let back = self.input.back
            && !self.asleep
            && !self.memory.deaf
            && self.on_top()
            && !editing
            && !self.memory.backed;
        self.memory.backed |= back;
        back
    }

    pub fn shortcut(&self, letter: char) -> bool {
        let edits = self.memory.writing.id.is_some() && "acvxyz".contains(letter);
        self.on_top() && !edits && !self.memory.deaf && self.input.shortcuts.contains(&letter)
    }

    pub fn pressed_outside(&self) -> bool {
        self.memory.fresh && self.on_top() && self.memory.under == EVERYTHING
    }

    pub fn gap(&mut self, height: f32) {
        self.flow.y += self.look.px(height);
    }

    pub fn space(&mut self, height: f32) -> Rect {
        let height = self.look.px(height);
        let place = [self.flow.left, self.flow.y, self.flow.width, height];
        self.flow.y += height + self.look.px(self.look.gap);
        place
    }

    pub fn key(&mut self, key: impl Hash) -> &mut Self {
        self.key = Some(mark(self.flow.parent, (key, "key")));
        self
    }

    pub fn within(&mut self, name: impl Hash, fill: impl FnOnce(&mut Ui<'_>)) {
        let parent = self.flow.parent;
        self.flow.parent = mark(parent, (name, "part"));
        fill(self);
        self.flow.parent = parent;
    }

    pub fn styled(&mut self, change: impl FnOnce(&mut Look), fill: impl FnOnce(&mut Ui<'_>)) {
        let look = self.look;
        change(&mut self.look);
        fill(self);
        self.look = look;
    }

    pub fn id(&mut self, name: impl Hash) -> u64 {
        let id = match self.key.take() {
            Some(key) => key,
            None => mark(self.flow.parent, name),
        };
        let times = self.memory.names.entry(id).or_insert(0);
        *times += 1;
        if *times == 1 { id } else { mark(id, *times) }
    }

    pub fn text_width(&mut self, text: &str, size: f32) -> f32 {
        let frame = self.memory.frame;
        self.memory.texts.width(self.pen, text, size, frame)
    }

    pub fn write(&mut self, text: &str, place: Rect, part: f32, size: f32, color: Color) {
        if text.is_empty() || self.is_hidden(place) {
            return;
        }
        let width = self.text_width(text, size);
        let baseline = place[1] + place[3] * 0.5 + size * 0.35;
        let cut = width > place[2] + 0.5;
        if !cut {
            let left = place[0] + (place[2] - width) * part;
            self.pen.text(text, [left, baseline], size, color);
        } else {
            let frame = self.memory.frame;
            let texts = &mut self.memory.texts;
            if texts.shorten(self.pen, text, size, place[2], frame) {
                self.pen.text(&texts.buffer, [place[0], baseline], size, color);
            }
        }
        self.note(Role::Text, text, place, cut, size);
    }

    pub(crate) fn note(&mut self, role: Role, name: &str, place: Rect, cut: bool, letters: f32) {
        let shown = common(place, self.flow.clip);
        if let Some(trace) = &mut self.memory.trace {
            trace.push(Seen {
                role,
                name: name.to_owned(),
                place,
                shown,
                level: self.memory.level,
                enabled: self.enabled,
                scrolled: self.flow.scroll.is_some(),
                cut,
                letters,
            });
        }
    }

    pub fn tile(&mut self, place: Rect, radius: f32, color: Color) {
        if color[3] > 0 && !self.is_hidden(place) {
            self.pen.tile(&Tile {
                place,
                radius,
                border: 0.0,
                color,
                edge: color,
            });
        }
    }

    pub fn boxed(&mut self, place: Rect, color: Color, edge: Color, border: f32) {
        if !self.is_hidden(place) {
            self.pen.tile(&Tile {
                place,
                radius: self.look.px(self.look.radius),
                border: self.look.px(border),
                color,
                edge,
            });
        }
    }

    pub fn draw(&mut self, picture: &Picture) {
        if !self.is_hidden(picture.place) {
            self.pen.picture(picture);
        }
    }

    pub fn nine(&mut self, nine: &Nine, [left, top, width, height]: Rect, part: f32) {
        if self.is_hidden([left, top, width, height]) {
            return;
        }
        let side = self
            .look
            .px(nine.shown)
            .min((width * 0.5).floor())
            .min((height * 0.5).floor());
        let rim = [
            nine.corner / nine.size[0].max(1.0),
            nine.corner / nine.size[1].max(1.0),
        ];
        let columns = [
            (left, side),
            (left + side, width - side * 2.0),
            (left + width - side, side),
        ];
        let rows = [
            (top, side),
            (top + side, height - side * 2.0),
            (top + height - side, side),
        ];
        let parts = |rim: f32| [(0.0, rim), (rim, 1.0 - rim * 2.0), (1.0 - rim, rim)];
        for ((y, high), (v, down)) in rows.into_iter().zip(parts(rim[1])) {
            for ((x, wide), (u, across)) in columns.into_iter().zip(parts(rim[0])) {
                if wide > 0.0 && high > 0.0 {
                    self.pen.picture(&Picture {
                        source: [u, v, across, down],
                        tint: faded(nine.tint, part),
                        ..Picture::new(nine.picture, [x, y, wide, high])
                    });
                }
            }
        }
    }

    pub(crate) fn restore_clip(&mut self) {
        let clip = self.flow.clip;
        let whole = [0.0, 0.0, self.size[0], self.size[1]];
        self.pen.clip((clip != whole).then_some(clip));
    }

    pub fn is_hidden(&self, place: Rect) -> bool {
        let [_, _, width, height] = common(place, self.flow.clip);
        width <= 0.0 || height <= 0.0
    }

    pub(crate) fn is_over(&self, place: Rect) -> bool {
        !self.asleep
            && self.on_top()
            && self.memory.under == self.flow.layer
            && self
                .input
                .pointer
                .is_some_and(|pointer| holds(place, pointer) && holds(self.flow.clip, pointer))
    }

    pub fn touch(&mut self, id: u64, place: Rect) -> Touch {
        self.sense(id, place, false)
    }

    pub(crate) fn sense(&mut self, id: u64, place: Rect, sideways: bool) -> Touch {
        self.last = Some((id, place));
        let over = !self.memory.by_keys && self.is_over(place);
        let on_top = self.on_top();
        let memory = &mut *self.memory;
        if over {
            memory.hovered = Some(id);
        }
        if !self.enabled || self.asleep {
            return Touch::default();
        }
        memory.spots.push(Spot {
            id,
            place,
            level: memory.level,
            sideways,
            scroll: self.flow.scroll,
            side: self.flow.side,
            window: memory.sheets.now,
        });
        if !on_top {
            return Touch::default();
        }
        let touch = memory.feel(id, over, self.input);
        let focused = memory.by_keys && !memory.deaf && memory.focus == Some(id);
        let by_key = focused && self.input.accept && memory.accepts && memory.writing.id.is_none();
        Touch {
            focused,
            clicked: touch.clicked || by_key,
            ..touch
        }
    }

    pub(crate) fn point_with(&mut self, touch: Touch, cursor: Cursor) {
        if touch.hovered || touch.held {
            self.memory.cursor = cursor;
        }
    }

    pub fn at(&mut self, name: impl Hash, place: Rect, fill: impl FnOnce(&mut Ui<'_>)) {
        let id = mark(self.flow.parent, (name, "at"));
        self.layer(id, place);
        let before = self.flow;
        let [left, y, width, height] = place;
        self.flow = Flow {
            parent: id,
            layer: id,
            scroll: None,
            side: None,
            clip: common(place, before.clip),
            left,
            y,
            width,
            bottom: y + height,
        };
        self.restore_clip();
        fill(self);
        self.flow = before;
        self.restore_clip();
    }

    pub fn tip(&mut self, text: &str) {
        let Some((id, place)) = self.last else { return };
        if !self.memory.by_keys && self.is_over(place) {
            self.memory.hovered = Some(id);
        }
        let target = if self.memory.by_keys {
            self.memory.focus.filter(|_| self.on_top())
        } else {
            self.memory.hovered
        };
        if target == Some(id) {
            self.memory.tip.clear();
            self.memory.tip.push_str(text);
            self.memory.tip_near = Some(place);
        }
    }

    pub(crate) fn rests_at(&mut self, place: Rect) {
        let id = mark(
            self.flow.parent,
            (place[0].to_bits(), place[1].to_bits(), "still"),
        );
        self.last = Some((id, place));
    }

    pub fn enabled(&mut self, enabled: bool, fill: impl FnOnce(&mut Ui<'_>)) {
        let before = self.enabled;
        self.enabled &= enabled;
        fill(self);
        self.enabled = before;
    }

    pub(crate) fn layer(&mut self, id: u64, place: Rect) {
        if !self.asleep {
            let (window, turn) = (self.memory.sheets.now, self.memory.layers.len() as u32);
            self.memory.layers.push(Layer {
                id,
                place,
                window,
                turn,
            });
        }
    }

    pub fn reveal(&mut self) {
        if let Some((id, _)) = self.last {
            self.memory.reveal(id);
        }
    }

    pub fn raise(&mut self) {
        let [width, height] = self.size;
        if self.memory.sheets.now == 0 {
            self.flush();
        } else {
            self.memory.sheets.cover();
        }
        self.memory.level += 1;
        self.layer(EVERYTHING, [0.0, 0.0, width, height]);
    }

    pub fn shade(&mut self) {
        self.raise();
        let [width, height] = self.size;
        self.tile([0.0, 0.0, width, height], 0.0, self.look.paint.shade);
    }
}
