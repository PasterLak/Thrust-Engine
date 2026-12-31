use crate::look::faded;
use crate::memory::Layer;
use crate::ui::Ui;
use crate::{Color, Pen, Picture, Rect, Tile};

enum Order {
    Tile(Tile),
    Text {
        end: usize,
        start: [f32; 2],
        size: f32,
        color: Color,
    },
    Clip(Option<Rect>),
    Picture(Picture),
}

#[derive(Default)]
pub(crate) struct Sheet {
    id: u64,
    orders: Vec<Order>,
    text: String,
}

#[derive(Default)]
pub(crate) struct Sheets {
    pub now: u64,
    waiting: Vec<Sheet>,
    spare: Vec<Sheet>,
    fronts: Vec<(u64, bool)>,
    above: u64,
    sorted: usize,
}

pub(crate) struct Recorder<'a> {
    pub inner: &'a mut dyn Pen,
    pub sheet: &'a mut Sheet,
}

pub(crate) struct Veil<'a> {
    pub inner: &'a mut dyn Pen,
    pub part: f32,
    pub shift: [f32; 2],
}

impl Pen for Recorder<'_> {
    fn width(&mut self, text: &str, size: f32) -> f32 {
        self.inner.width(text, size)
    }

    fn tile(&mut self, tile: &Tile) {
        self.sheet.orders.push(Order::Tile(*tile));
    }

    fn text(&mut self, text: &str, start: [f32; 2], size: f32, color: Color) {
        self.sheet.text.push_str(text);
        self.sheet.orders.push(Order::Text {
            end: self.sheet.text.len(),
            start,
            size,
            color,
        });
    }

    fn clip(&mut self, area: Option<Rect>) {
        self.sheet.orders.push(Order::Clip(area));
    }

    fn picture(&mut self, picture: &Picture) {
        self.sheet.orders.push(Order::Picture(*picture));
    }
}

impl Veil<'_> {
    fn moved(&self, [left, top, width, height]: Rect) -> Rect {
        [left + self.shift[0], top + self.shift[1], width, height]
    }
}

impl Pen for Veil<'_> {
    fn width(&mut self, text: &str, size: f32) -> f32 {
        self.inner.width(text, size)
    }

    fn tile(&mut self, tile: &Tile) {
        self.inner.tile(&Tile {
            place: self.moved(tile.place),
            color: faded(tile.color, self.part),
            edge: faded(tile.edge, self.part),
            ..*tile
        });
    }

    fn text(&mut self, text: &str, [x, y]: [f32; 2], size: f32, color: Color) {
        let start = [x + self.shift[0], y + self.shift[1]];
        self.inner.text(text, start, size, faded(color, self.part));
    }

    fn clip(&mut self, area: Option<Rect>) {
        self.inner.clip(area.map(|area| self.moved(area)));
    }

    fn picture(&mut self, picture: &Picture) {
        self.inner.picture(&Picture {
            place: self.moved(picture.place),
            tint: faded(picture.tint, self.part),
            ..*picture
        });
    }
}

impl Sheet {
    fn replay(&mut self, pen: &mut dyn Pen) {
        let mut from = 0;
        pen.clip(None);
        for order in self.orders.drain(..) {
            match order {
                Order::Tile(tile) => pen.tile(&tile),
                Order::Text {
                    end,
                    start,
                    size,
                    color,
                } => {
                    pen.text(&self.text[from..end], start, size, color);
                    from = end;
                }
                Order::Clip(area) => pen.clip(area),
                Order::Picture(picture) => pen.picture(&picture),
            }
        }
        self.text.clear();
    }
}

impl Sheets {
    pub fn begin(&mut self) {
        self.fronts.retain(|(_, shown)| *shown);
        self.fronts.iter_mut().for_each(|(_, shown)| *shown = false);
        (self.now, self.above, self.sorted) = (0, 0, 0);
    }

    pub fn raise(&mut self, id: u64) {
        if let Some(place) = self.fronts.iter().position(|(own, _)| *own == id) {
            let front = self.fronts.remove(place);
            self.fronts.push(front);
        }
    }

    pub fn open(&mut self, id: u64) -> Sheet {
        match self.fronts.iter_mut().find(|(own, _)| *own == id) {
            Some((_, shown)) => *shown = true,
            None => self.fronts.push((id, true)),
        }
        let mut sheet = self.spare.pop().unwrap_or_default();
        sheet.id = id;
        sheet
    }

    pub fn close(&mut self, sheet: Sheet) {
        self.waiting.push(sheet);
    }

    pub fn cover(&mut self) {
        self.above = self.now;
    }

    fn rank(&self, id: u64) -> usize {
        match self.fronts.iter().position(|(own, _)| *own == id) {
            _ if id != 0 && id == self.above => usize::MAX,
            Some(place) => place + 1,
            None => 0,
        }
    }

    fn sort(&mut self, layers: &mut [Layer]) {
        let from = self.sorted.min(layers.len());
        layers[from..].sort_unstable_by_key(|layer| (self.rank(layer.window), layer.turn));
        self.sorted = layers.len();
        let mut waiting = std::mem::take(&mut self.waiting);
        waiting.sort_unstable_by_key(|sheet| self.rank(sheet.id));
        self.waiting = waiting;
    }
}

impl Ui<'_> {
    pub(crate) fn flush(&mut self) {
        let memory = &mut *self.memory;
        memory.sheets.sort(&mut memory.layers);
        if memory.sheets.waiting.is_empty() {
            return;
        }
        while !memory.sheets.waiting.is_empty() {
            let mut sheet = memory.sheets.waiting.remove(0);
            sheet.replay(self.pen);
            memory.sheets.spare.push(sheet);
        }
        self.restore_clip();
    }

    pub(crate) fn apart(&mut self, id: u64, fill: impl FnOnce(&mut Ui<'_>)) {
        let mut sheet = self.memory.sheets.open(id);
        let before = std::mem::replace(&mut self.memory.sheets.now, id);
        let mut recorder = Recorder {
            inner: &mut *self.pen,
            sheet: &mut sheet,
        };
        let mut veil = Veil {
            inner: &mut recorder,
            part: self.part,
            shift: [0.0; 2],
        };
        let mut flow = self.flow;
        (flow.clip, flow.scroll, flow.side) = ([0.0, 0.0, self.size[0], self.size[1]], None, None);
        let mut ui = Ui {
            memory: &mut *self.memory,
            pen: &mut veil,
            look: self.look,
            input: self.input,
            size: self.size,
            flow,
            enabled: self.enabled,
            last: None,
            key: None,
            part: self.part,
            asleep: self.asleep,
        };
        fill(&mut ui);
        self.last = ui.last;
        self.memory.sheets.now = before;
        self.memory.sheets.close(sheet);
    }

    pub fn faded(&mut self, part: f32, shift: [f32; 2], fill: impl FnOnce(&mut Ui<'_>)) {
        let mut veil = Veil {
            inner: &mut *self.pen,
            part,
            shift,
        };
        let mut ui = Ui {
            memory: &mut *self.memory,
            pen: &mut veil,
            look: self.look,
            input: self.input,
            size: self.size,
            flow: self.flow,
            enabled: self.enabled,
            last: self.last,
            key: self.key,
            part: self.part * part,
            asleep: self.asleep,
        };
        fill(&mut ui);
        (self.flow, self.last, self.key) = (ui.flow, ui.last, ui.key);
    }

    pub fn appear(&mut self, name: &str, shown: bool, fill: impl FnOnce(&mut Ui<'_>)) -> bool {
        let id = crate::memory::mark(self.flow.parent, (name, "appear"));
        let part = self.memory.glow(id, shown, self.input.delta);
        if part <= 0.0 {
            return false;
        }
        let asleep = self.asleep;
        self.asleep |= !shown;
        let shift = [0.0, (self.look.px(24.0) * (1.0 - part)).round()];
        self.faded(part, shift, fill);
        self.asleep = asleep;
        true
    }

    pub fn ease(&mut self, name: &str, target: f32) -> f32 {
        let id = crate::memory::mark(self.flow.parent, (name, "ease"));
        self.memory.ease(id, target, self.input.delta)
    }
}
