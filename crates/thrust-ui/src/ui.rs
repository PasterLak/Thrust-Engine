use crate::look::faded;
use crate::memory::{Layer, Memory, Spot, mark};
use crate::{Color, Look, Pen, Rect, Tile, UiInput};
use std::hash::Hash;
use thrust_text::{Align, cut, next_line, reads_from_right};

const TIP_WAIT: f32 = 0.5;
const TIP_WIDTH: f32 = 480.0;
const SCROLL_ROWS: f32 = 1.5;
const BAR: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    Middle,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    At([f32; 2]),
}

pub struct Ui<'a> {
    pub(crate) memory: &'a mut Memory,
    pub(crate) pen: &'a mut dyn Pen,
    pub(crate) look: &'a Look,
    pub(crate) input: &'a UiInput,
    size: [f32; 2],
    parent: u64,
    layer: u64,
    scroll: Option<u64>,
    pub(crate) clip: Rect,
    pub(crate) enabled: bool,
    left: f32,
    y: f32,
    width: f32,
    last: Option<(u64, Rect)>,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Touch {
    pub hovered: bool,
    pub focused: bool,
    pub held: bool,
    pub clicked: bool,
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

fn tip_lines(
    pen: &mut dyn Pen,
    text: &str,
    [room, letters]: [f32; 2],
    mut each: impl FnMut(&mut dyn Pen, &str, f32),
) {
    for mut rest in text.split('\n') {
        loop {
            let (shown, next) = next_line(rest, room, |part| pen.width(part, letters));
            let wide = pen.width(&rest[..shown], letters);
            each(&mut *pen, &rest[..shown], wide);
            rest = &rest[next..];
            if rest.is_empty() {
                break;
            }
        }
    }
}

impl Memory {
    pub(crate) fn show_tip(&mut self, pen: &mut dyn Pen, look: &Look, size: [f32; 2]) {
        let Some((text, near)) = self.tip.take().filter(|_| self.hover_time > TIP_WAIT) else {
            return;
        };
        let letters = look.px(look.letters * 0.85);
        let pad = look.px(8.0);
        let room = look.px(TIP_WIDTH).min(size[0] - pad * 2.0);
        let (mut width, mut count) = (0.0_f32, 0.0);
        tip_lines(pen, &text, [room, letters], |_, _, wide| {
            width = width.max(wide + pad * 2.0);
            count += 1.0;
        });
        let height = letters * 1.3 * count + pad;
        let left = near[0].min(size[0] - width).max(0.0);
        let under = near[1] + near[3] + pad * 0.5;
        let top = if under + height > size[1] {
            near[1] - height - pad * 0.5
        } else {
            under
        };
        pen.tile(&Tile {
            place: [left, top, width, height],
            radius: look.px(look.radius * 0.6),
            border: look.px(1.0),
            color: faded(look.paint.panel, 1.08),
            edge: look.paint.edge,
        });
        let mut baseline = top + pad * 0.5 + letters;
        tip_lines(pen, &text, [room, letters], |pen, line, wide| {
            let side = Align::Start.share(reads_from_right(line));
            let start = left + pad + (width - pad * 2.0 - wide) * side;
            pen.text(line, [start, baseline], letters, look.paint.text);
            baseline += letters * 1.3;
        });
    }
}

impl<'a> Ui<'a> {
    pub(crate) fn new(
        memory: &'a mut Memory,
        pen: &'a mut dyn Pen,
        look: &'a Look,
        input: &'a UiInput,
        size: [f32; 2],
    ) -> Self {
        Self {
            memory,
            pen,
            look,
            input,
            size,
            parent: 0,
            layer: 0,
            scroll: None,
            clip: [0.0, 0.0, size[0], size[1]],
            enabled: true,
            left: 0.0,
            y: 0.0,
            width: size[0],
            last: None,
        }
    }

    pub fn look(&self) -> &Look {
        self.look
    }

    pub fn size(&self) -> [f32; 2] {
        self.size
    }

    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn pen(&mut self) -> &mut dyn Pen {
        self.pen
    }

    pub fn back(&self) -> bool {
        self.input.back && self.memory.editing.is_none()
    }

    pub fn gap(&mut self, height: f32) {
        self.y += self.look.px(height);
    }

    pub fn space(&mut self, height: f32) -> Rect {
        let height = self.look.px(height);
        let place = [self.left, self.y, self.width, height];
        self.y += height + self.look.px(self.look.gap);
        place
    }

    pub(crate) fn id(&mut self, name: impl Hash) -> u64 {
        let mut id = mark(self.parent, name);
        while self.memory.spots.iter().any(|spot| spot.id == id) {
            id = mark(id, "again");
        }
        id
    }

    pub(crate) fn write(&mut self, text: &str, place: Rect, part: f32, size: f32, color: Color) {
        if self.is_hidden(place) {
            return;
        }
        let width = self.pen.width(text, size);
        let baseline = place[1] + place[3] * 0.5 + size * 0.35;
        if width <= place[2] {
            let left = place[0] + (place[2] - width) * part;
            self.pen.text(text, [left, baseline], size, color);
            return;
        }
        let mut buffer = std::mem::take(&mut self.memory.buffer);
        let mut shorten = |part: &str| {
            buffer.clear();
            buffer.push_str(part);
            buffer.push('…');
            self.pen.width(&buffer, size)
        };
        let end = cut(text, place[2], &mut shorten);
        if shorten(&text[..end]) <= place[2] {
            self.pen.text(&buffer, [place[0], baseline], size, color);
        }
        self.memory.buffer = buffer;
    }

    pub(crate) fn tile(&mut self, place: Rect, radius: f32, color: Color) {
        if !self.is_hidden(place) {
            self.pen.tile(&Tile {
                place,
                radius,
                border: 0.0,
                color,
                edge: color,
            });
        }
    }

    pub(crate) fn frame(&mut self, place: Rect, color: Color, edge: Color, border: f32) {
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

    pub(crate) fn restore_clip(&mut self) {
        let whole = [0.0, 0.0, self.size[0], self.size[1]];
        self.pen.clip((self.clip != whole).then_some(self.clip));
    }

    fn is_hidden(&self, place: Rect) -> bool {
        let [_, _, width, height] = common(place, self.clip);
        width <= 0.0 || height <= 0.0
    }

    pub(crate) fn touch(&mut self, id: u64, place: Rect, sideways: bool) -> Touch {
        self.last = Some((id, place));
        let memory = &mut *self.memory;
        if !self.enabled {
            return Touch::default();
        }
        memory.spots.push(Spot {
            id,
            place,
            level: memory.level,
            sideways,
            scroll: self.scroll,
        });
        if memory.level != memory.top_level {
            return Touch::default();
        }
        let pointer = self.input.pointer.filter(|_| !memory.by_keys);
        let over = pointer.is_some_and(|pointer| {
            let layers = memory.below.iter().rev();
            let mut top = layers.filter(|layer| holds(layer.place, pointer));
            let top = top.next().map_or(0, |layer| layer.id);
            holds(common(place, self.clip), pointer) && top == self.layer
        });
        let grabbed = memory.grabbed == Some(id);
        let free = memory.grabbed.is_none() && (!self.input.down || memory.fresh);
        let hovered = over && (grabbed || free);
        if hovered && memory.fresh {
            (memory.grabbed, memory.focus) = (Some(id), Some(id));
        }
        if hovered {
            memory.hovered = Some(id);
        }
        let focused = memory.by_keys && memory.focus == Some(id);
        Touch {
            hovered,
            focused,
            held: memory.grabbed == Some(id) && self.input.down,
            clicked: hovered && grabbed && !self.input.down
                || focused && self.input.accept && memory.accepts && memory.editing.is_none(),
        }
    }

    pub fn tip(&mut self, text: &str) {
        let hovered = self.memory.hovered;
        if let Some((_, place)) = self.last.filter(|(id, _)| Some(*id) == hovered) {
            self.memory.tip = Some((text.to_owned(), place));
        }
    }

    pub fn enabled(&mut self, enabled: bool, fill: impl FnOnce(&mut Ui<'_>)) {
        let before = self.enabled;
        self.enabled &= enabled;
        fill(self);
        self.enabled = before;
    }

    pub fn shade(&mut self) {
        let [width, height] = self.size;
        self.memory.level += 1;
        self.memory.layers.push(Layer {
            id: u64::MAX,
            place: [0.0, 0.0, width, height],
        });
        self.tile([0.0, 0.0, width, height], 0.0, self.look.paint.shade);
    }

    pub fn panel(&mut self, name: &str, place: Place, width: f32, fill: impl FnOnce(&mut Ui<'_>)) {
        let id = mark(self.parent, (name, "panel"));
        let margin = self.look.px(self.look.margin);
        let height = *self.memory.heights.get(id);
        let known = height > 0.0;
        let width = self.look.px(width).min(self.size[0]);
        let [right, bottom] = [self.size[0] - width - margin, self.size[1] - height - margin];
        let [left, top] = match place {
            Place::Middle => [(self.size[0] - width) * 0.5, (self.size[1] - height) * 0.5],
            Place::TopLeft => [margin; 2],
            Place::TopRight => [right, margin],
            Place::BottomLeft => [margin, bottom],
            Place::BottomRight => [right, bottom],
            Place::At(corner) => corner,
        };
        let [left, top] = [left.max(0.0).round(), top.max(0.0).round()];
        let full = [left, top, width, height];
        self.memory.layers.push(Layer { id, place: full });
        let paint = &self.look.paint;
        if known {
            self.frame(full, paint.panel, paint.edge, 1.0);
        } else {
            self.memory.unsettle();
        }
        let clip = if known { self.clip } else { [0.0; 4] };
        let mut inner = Ui {
            memory: &mut *self.memory,
            pen: &mut *self.pen,
            look: self.look,
            input: self.input,
            size: self.size,
            parent: id,
            layer: id,
            scroll: None,
            clip,
            enabled: self.enabled,
            left: left + margin,
            y: top + margin,
            width: width - margin * 2.0,
            last: None,
        };
        fill(&mut inner);
        let end = inner.y - self.look.px(self.look.gap) + margin;
        let height = self.memory.heights.get(id);
        if *height != end - top {
            *height = end - top;
            self.memory.unsettle();
        }
    }

    pub fn row(&mut self, parts: &[f32], mut fill: impl FnMut(&mut Ui<'_>, usize)) {
        let gap = self.look.px(self.look.gap);
        let whole: f32 = parts.iter().sum();
        let room = self.width - gap * (parts.len().max(1) - 1) as f32;
        let (left, width, top) = (self.left, self.width, self.y);
        let (mut x, mut bottom) = (left, top);
        for (index, part) in parts.iter().enumerate() {
            let own = room * part / whole;
            (self.left, self.width, self.y) = (x.round(), own.round(), top);
            fill(self, index);
            bottom = bottom.max(self.y);
            x += own + gap;
        }
        (self.left, self.width, self.y) = (left, width, bottom);
    }

    pub fn scroll(&mut self, name: &str, height: f32, fill: impl FnOnce(&mut Ui<'_>)) {
        let id = mark(self.parent, (name, "scroll"));
        let [left, top, width, height] = self.space(height);
        let area = [left, top, width, height];
        let before = *self.memory.heights.get(id);
        let most = (before - height).max(0.0);
        let bar = self.look.px(BAR);
        let mut offset = *self.memory.scrolls.get(id);
        let over = self.input.pointer.is_some_and(|pointer| holds(area, pointer));
        if over && self.memory.level == self.memory.top_level {
            offset -= self.input.scroll * self.look.px(self.look.row) * SCROLL_ROWS;
        }
        if self.memory.by_keys
            && let Some(focus) = self.memory.focus
            && let Some(spot) = self
                .memory
                .shown
                .iter()
                .find(|spot| spot.id == focus && spot.scroll == Some(id))
        {
            let margin = self.look.px(self.look.gap);
            offset += (spot.place[1] + spot.place[3] + margin - top - height).max(0.0);
            offset -= (top + margin - spot.place[1]).max(0.0);
        }
        if most > 0.0 {
            offset = self.drag_bar(id, area, before, offset);
        }
        let offset = offset.clamp(0.0, most).round();
        if std::mem::replace(self.memory.scrolls.get(id), offset) != offset {
            self.memory.unsettle();
        }
        let clip = common(area, self.clip);
        self.pen.clip(Some(clip));
        let mut inner = Ui {
            memory: &mut *self.memory,
            pen: &mut *self.pen,
            look: self.look,
            input: self.input,
            size: self.size,
            parent: self.parent,
            layer: self.layer,
            scroll: Some(id),
            clip,
            enabled: self.enabled,
            left,
            y: top - offset,
            width: if most > 0.0 { width - bar * 2.0 } else { width },
            last: None,
        };
        fill(&mut inner);
        let content = inner.y + offset - top - self.look.px(self.look.gap);
        self.restore_clip();
        let known = self.memory.heights.get(id);
        if *known != content {
            *known = content;
            self.memory.unsettle();
        }
    }

    fn drag_bar(&mut self, id: u64, [left, top, width, height]: Rect, content: f32, offset: f32) -> f32 {
        let bar = self.look.px(BAR);
        let grip = (height * height / content).max(bar * 4.0);
        let track = height - grip;
        let most = content - height;
        let place = |offset: f32| {
            let down = track * (offset / most).clamp(0.0, 1.0);
            [left + width - bar, top + down, bar, grip]
        };
        let memory = &mut *self.memory;
        let mut offset = offset;
        let bar_id = mark(id, "bar");
        if let Some([x, y]) = self.input.pointer.filter(|_| memory.level == memory.top_level) {
            let near = x >= left + width - bar * 2.0 && x < left + width;
            if memory.fresh && near && y >= top && y < top + height {
                memory.grabbed = Some(bar_id);
            }
            if memory.grabbed == Some(bar_id) {
                offset = (y - top - grip * 0.5) / track * most;
            }
        }
        let lit = memory.grabbed == Some(bar_id);
        let paint = &self.look.paint;
        let color = if lit { paint.accent } else { paint.lit };
        self.tile(place(offset), bar * 0.5, color);
        offset
    }
}
