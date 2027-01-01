use crate::fields::Writing;
use crate::notices::Notices;
use crate::popups::List;
use crate::sheets::Sheets;
use crate::sideways::Slip;
use crate::table::Table;
use crate::texts::Texts;
use crate::ui::{Seen, Touch, Ui, holds};
use crate::{Cursor, Look, Pen, PictureId, Rect, UiInput};
use std::fmt::Write;
use std::hash::{Hash, Hasher};
use thrust_core::{QuickHasher, QuickMap};

const GLOW: f32 = 12.0;
const MOVED: f32 = 1.5;
const SWIPE: f32 = 8.0;
const TWICE: f32 = 0.35;
const SWEEP: u32 = 64;
const MOST_KEPT: usize = 256;
const REVEALS: u8 = 4;
pub(crate) const EVERYTHING: u64 = u64::MAX;
pub(crate) const NOTHING: u64 = u64::MAX;

#[derive(Clone, Copy)]
pub(crate) struct Spot {
    pub id: u64,
    pub place: Rect,
    pub level: u32,
    pub sideways: bool,
    pub scroll: Option<u64>,
    pub side: Option<u64>,
    pub window: u64,
}

#[derive(Clone, Copy)]
pub(crate) struct Layer {
    pub id: u64,
    pub place: Rect,
    pub window: u64,
    pub turn: u32,
}

#[derive(Clone, Copy)]
pub(crate) struct View {
    pub id: u64,
    pub layer: u64,
    pub place: Rect,
    pub area: Rect,
    pub parent: Option<u64>,
    pub offset: f32,
    pub most: f32,
}

pub(crate) fn rolling(views: &[View], under: u64, pointer: [f32; 2], way: f32) -> Option<u64> {
    let near = views.iter().rev();
    let mut near = near.filter(|view| view.most > 0.0 && view.layer == under && holds(view.place, pointer));
    let moves = |view: &&View| match way {
        way if way > 0.0 => view.offset > 0.5,
        way if way < 0.0 => view.offset < view.most - 0.5,
        _ => true,
    };
    let first = near.clone().next();
    near.find(moves).or(first).map(|view| view.id)
}

#[derive(Clone, Copy)]
pub(crate) struct Swipe {
    pub view: u64,
    pub start: [f32; 2],
    pub last: f32,
    pub active: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct Carried {
    pub payload: u64,
    pub picture: Option<PictureId>,
}

#[derive(Default)]
pub struct Memory {
    pub(crate) frame: u32,
    pub(crate) names: QuickMap<u64, u32>,
    pub(crate) spots: Vec<Spot>,
    pub(crate) shown: Vec<Spot>,
    pub(crate) layers: Vec<Layer>,
    pub(crate) below: Vec<Layer>,
    pub(crate) views: Vec<View>,
    pub(crate) followed: Vec<(u64, Rect)>,
    pub(crate) sheets: Sheets,
    pub(crate) deaf: bool,
    pub(crate) listens: bool,
    reveal: Option<(u64, u8)>,
    pub(crate) level: u32,
    pub(crate) top_level: u32,
    pub(crate) under: u64,
    pub(crate) wheel: Option<u64>,
    pub(crate) swipe: Option<Swipe>,
    pub(crate) slip: Option<Slip>,
    pub(crate) pushed: f32,
    pub(crate) fling: Option<(u64, f32)>,
    pub(crate) focus: Option<u64>,
    pub(crate) wanted: Option<u64>,
    rested: Vec<Option<u64>>,
    pub(crate) by_keys: bool,
    pub(crate) cursor: Cursor,
    pub(crate) accepts: bool,
    pub(crate) backed: bool,
    pub(crate) grabbed: Option<u64>,
    pub(crate) grabbed_at: [f32; 2],
    pub(crate) fresh: bool,
    pub(crate) second: bool,
    pub(crate) twice: bool,
    pub(crate) held_time: f32,
    since_press: f32,
    pressed_at: [f32; 2],
    pub(crate) carried: Option<Carried>,
    pub(crate) writing: Writing,
    pub(crate) glow: Table<f32>,
    pub(crate) heights: Table<f32>,
    pub(crate) scrolls: Table<[f32; 2]>,
    pub(crate) moved: Table<[f32; 2]>,
    pub(crate) sized: Table<[f32; 2]>,
    pub(crate) opened: Table<bool>,
    pub(crate) eased: Table<Option<f32>>,
    pub(crate) notices: Notices,
    pub(crate) cells: Table<f32>,
    pub(crate) texts: Texts,
    pub(crate) list: List,
    pub(crate) tip: String,
    pub(crate) tip_near: Option<Rect>,
    pub(crate) hover_time: f32,
    pub(crate) hovered: Option<u64>,
    before: Option<u64>,
    pub(crate) trace: Option<Vec<Seen>>,
    was_down: bool,
    was_second: bool,
    pub(crate) pointer: Option<[f32; 2]>,
    pub(crate) settled: bool,
}

pub(crate) fn mark(parent: u64, name: impl Hash) -> u64 {
    let mut hasher = QuickHasher::default();
    parent.hash(&mut hasher);
    name.hash(&mut hasher);
    hasher.finish()
}

impl Memory {
    pub fn frame(
        &mut self,
        pen: &mut dyn Pen,
        look: &Look,
        input: &UiInput,
        size: [f32; 2],
        fill: impl FnOnce(&mut Ui<'_>),
    ) {
        self.open(look, input);
        fill(&mut self.part(pen, look, input, size));
        self.close(pen, look, input, size);
    }

    pub fn open(&mut self, look: &Look, input: &UiInput) {
        self.begin(input, look);
    }

    pub fn part<'a>(
        &'a mut self,
        pen: &'a mut dyn Pen,
        look: &Look,
        input: &'a UiInput,
        size: [f32; 2],
    ) -> Ui<'a> {
        Ui::new(self, pen, look, input, size)
    }

    pub fn close(&mut self, pen: &mut dyn Pen, look: &Look, input: &UiInput, size: [f32; 2]) {
        let mut ui = self.part(pen, look, input, size);
        ui.flush();
        ui.show_list();
        ui.show_notices();
        ui.show_carried();
        ui.show_tip();
        self.end(input);
    }

    pub fn is_held(&self) -> bool {
        self.grabbed.is_some()
    }

    pub fn pressed_twice(&self) -> bool {
        self.twice
    }

    pub fn is_covered(&self) -> bool {
        self.top_level > 0
    }

    pub fn cursor(&self) -> Cursor {
        self.cursor
    }

    pub fn feel(&mut self, id: u64, over: bool, input: &UiInput) -> Touch {
        let grabbed = self.grabbed == Some(id);
        let free = self.grabbed.is_none()
            && (!input.down || self.fresh)
            && self.swipe.is_none_or(|swipe| !swipe.active);
        let hovered = over && (grabbed || free);
        let pressed = hovered && self.fresh;
        if pressed {
            (self.grabbed, self.focus) = (Some(id), Some(id));
            self.grabbed_at = input.pointer.unwrap_or_default();
        }
        let second = over && self.second;
        if second {
            self.grabbed = None;
        }
        let held = self.grabbed == Some(id) && !second;
        Touch {
            hovered,
            focused: false,
            pressed,
            held: held && input.down,
            clicked: hovered && grabbed && held && !input.down && self.carried.is_none(),
            twice: pressed && self.twice,
            second,
        }
    }

    pub fn focus(&mut self, panel: &str, name: &str) {
        self.wanted = Some(mark(mark(0, (panel, "panel")), name));
        self.by_keys = true;
    }

    pub fn wants_keys(&mut self) {
        self.by_keys = true;
    }

    pub fn takes_text(&self) -> bool {
        self.writing.id.is_some()
    }

    pub fn writing_at(&self) -> Option<Rect> {
        self.writing.at
    }

    pub fn stop_writing(&mut self) {
        self.writing.left = self.writing.id.take().or(self.writing.left);
    }

    pub fn copied(&mut self) -> Option<String> {
        self.writing.copied.take()
    }

    pub fn takes_pointer(&self) -> bool {
        let over = |pointer: [f32; 2]| self.layers.iter().any(|layer| holds(layer.place, pointer));
        self.grabbed.is_some() || self.carried.is_some() || self.pointer.is_some_and(over)
    }

    pub fn is_settled(&self) -> bool {
        self.settled
    }

    pub fn watch(&mut self, watched: bool) {
        self.trace = watched.then(Vec::new);
    }

    pub fn seen(&self) -> &[Seen] {
        self.trace.as_deref().unwrap_or_default()
    }

    pub fn find(&self, name: &str) -> Option<&Seen> {
        let mut widgets = self
            .seen()
            .iter()
            .rev()
            .filter(|seen| seen.role != crate::Role::Text);
        widgets.find(|seen| seen.name == name && seen.shown[2] > 0.0 && seen.shown[3] > 0.0)
    }

    pub fn fonts_changed(&mut self) {
        self.texts = Texts::default();
    }

    fn begin(&mut self, input: &UiInput, look: &Look) {
        self.frame = self.frame.wrapping_add(1);
        self.sheets.begin();
        self.fresh = input.down && !self.was_down;
        self.second = input.second && !self.was_second;
        self.since_press += input.delta;
        let near = input.pointer.is_some_and(|pointer| {
            let away = [0, 1].map(|axis| (pointer[axis] - self.pressed_at[axis]).abs());
            away[0].max(away[1]) < look.px(SWIPE)
        });
        self.twice = self.fresh && near && self.since_press < TWICE;
        (self.writing.left, self.writing.at) = (None, None);
        if self.fresh {
            (self.grabbed, self.fling, self.held_time) = (None, None, 0.0);
            self.since_press = 0.0;
            self.pressed_at = input.pointer.unwrap_or_default();
            self.writing.left = self.writing.id.take();
        }
        let moved = match (self.pointer, input.pointer) {
            (Some([a, b]), Some([c, d])) => (a - c).abs().max((b - d).abs()) > MOVED,
            (before, now) => before.is_some() != now.is_some(),
        };
        if moved || self.fresh {
            self.by_keys = input.pointer.is_none() && self.by_keys;
            self.pointer = input.pointer;
        }
        self.accepts = self.by_keys;
        self.deaf = std::mem::take(&mut self.listens);
        if input.tab != 0 && !self.deaf {
            self.writing.left = self.writing.id.take().or(self.writing.left);
            self.by_keys = true;
            self.next_spot(input.tab);
        } else if !self.deaf && self.writing.id.is_none() && (input.step != [0; 2] || input.accept) {
            let was = std::mem::replace(&mut self.by_keys, true);
            if was || self.focus.is_none() {
                self.walk(input.step);
            }
        }
        std::mem::swap(&mut self.spots, &mut self.shown);
        std::mem::swap(&mut self.layers, &mut self.below);
        (self.top_level, self.level) = (self.level, 0);
        let over = |place: Rect| input.pointer.is_some_and(|pointer| holds(place, pointer));
        let top = self.below.iter().rev().find(|layer| over(layer.place));
        self.under = top.map_or(0, |layer| layer.id);
        let window = top.map_or(0, |layer| layer.window);
        self.wheel = input
            .pointer
            .and_then(|pointer| rolling(&self.views, self.under, pointer, input.scroll));
        if self.fresh {
            self.sheets.raise(window);
        }
        self.follow();
        self.swipe(input, look);
        self.spots.clear();
        self.layers.clear();
        self.views.clear();
        self.names.clear();
        if let Some(trace) = &mut self.trace {
            trace.clear();
        }
        (self.before, self.hovered) = (self.hovered, None);
        (self.settled, self.backed) = (true, false);
        self.cursor = Cursor::Arrow;
        self.list.alive = false;
        self.tip_near = None;
    }

    fn end(&mut self, input: &UiInput) {
        if !input.down {
            (self.grabbed, self.carried) = (None, None);
        }
        (self.was_down, self.was_second) = (input.down, input.second);
        self.writing.rest();
        let target = if self.by_keys { self.focus } else { self.hovered };
        if target.is_some() && (self.by_keys || self.hovered == self.before) {
            self.hover_time += input.delta;
        } else {
            self.hover_time = 0.0;
        }
        if input.step != [0; 2] || input.tab != 0 {
            self.hover_time = 0.0;
        }
        if self.frame.is_multiple_of(SWEEP) {
            self.glow.sweep(self.frame);
            self.heights.sweep(self.frame);
            self.scrolls.sweep(self.frame);
            self.moved.trim(MOST_KEPT, self.frame);
            self.sized.trim(MOST_KEPT, self.frame);
            self.opened.trim(MOST_KEPT, self.frame);
            self.eased.sweep(self.frame);
            self.cells.sweep(self.frame);
            self.texts.sweep(self.frame);
        }
        self.settled &= self.level == self.top_level && self.wanted.is_none();
        while self.rested.len() < self.level as usize {
            self.rested.push(self.focus.take());
        }
        while self.rested.len() > self.level as usize {
            self.focus = self.rested.pop().flatten();
        }
        self.focus = self.wanted.take().or(self.focus);
        let known = |wanted: Option<u64>| {
            let mut spots = self.spots.iter().filter(|spot| spot.level == self.level);
            wanted.filter(|id| spots.any(|spot| spot.id == *id))
        };
        (self.writing.id, self.focus) = (known(self.writing.id), known(self.focus));
        if self.focus.is_none() && self.by_keys {
            self.walk([0; 2]);
        }
    }

    fn follow(&mut self) {
        self.followed.clear();
        let revealed = match &mut self.reveal {
            Some((id, left)) => {
                *left -= 1;
                Some(*id)
            }
            None => None,
        };
        self.reveal = self.reveal.filter(|(_, left)| *left > 0);
        let Some(wanted) = revealed.or(self.focus.filter(|_| self.by_keys)) else {
            return;
        };
        let Some(spot) = self.shown.iter().find(|spot| spot.id == wanted) else {
            return;
        };
        if self.by_keys {
            self.sheets.raise(spot.window);
        }
        let (mut target, mut next) = (spot.place, spot.scroll);
        while let Some(view) = next.and_then(|id| self.views.iter().find(|view| view.id == id)) {
            self.followed.push((view.id, target));
            let [_, top, _, height] = view.area;
            let low = target[1].clamp(top, (top + height - target[3]).max(top));
            target = [target[0], low, target[2], target[3].min(height)];
            next = view.parent;
        }
    }

    pub(crate) fn reveal(&mut self, id: u64) {
        self.reveal = Some((id, REVEALS));
        self.settled = false;
    }

    pub fn save(&self) -> String {
        let mut text = String::new();
        for (id, [x, y]) in self.moved.each().filter(|(_, moved)| **moved != [0.0; 2]) {
            let _ = writeln!(text, "moved {id} {x} {y}");
        }
        for (id, [x, y]) in self.sized.each().filter(|(_, sized)| **sized != [0.0; 2]) {
            let _ = writeln!(text, "sized {id} {x} {y}");
        }
        for (id, _) in self.opened.each().filter(|(_, open)| **open) {
            let _ = writeln!(text, "open {id}");
        }
        text
    }

    pub fn load(&mut self, text: &str) {
        for line in text.lines().take(MOST_KEPT * 3) {
            let mut words = line.split(' ');
            let (kind, id) = (words.next(), words.next().and_then(|id| id.parse().ok()));
            let mut number = || words.next()?.parse().ok().filter(|value: &f32| value.is_finite());
            match (kind, id) {
                (Some(kind @ ("moved" | "sized")), Some(id)) => {
                    if let (Some(x), Some(y)) = (number(), number()) {
                        let sized = kind == "sized";
                        let table = if sized { &mut self.sized } else { &mut self.moved };
                        table.put(id, self.frame, [x, y]);
                    }
                }
                (Some("open"), Some(id)) => self.opened.put(id, self.frame, true),
                _ => {}
            }
        }
    }

    pub fn ease(&mut self, id: u64, target: f32, delta: f32) -> f32 {
        let eased = self.eased.get(id, self.frame);
        let value = eased.get_or_insert(target);
        *value += (target - *value) * (delta * GLOW).min(1.0);
        if (target - *value).abs() < 0.01 {
            *value = target;
        } else {
            self.settled = false;
        }
        *value
    }

    pub(crate) fn unsettle(&mut self) {
        self.settled = false;
    }

    pub fn glow(&mut self, id: u64, lit: bool, delta: f32) -> f32 {
        if !lit && !self.glow.known(id) {
            return 0.0;
        }
        let glow = self.glow.get(id, self.frame);
        let target = f32::from(u8::from(lit));
        *glow += (target - *glow) * (delta * GLOW).min(1.0);
        if (target - *glow).abs() < 0.01 {
            *glow = target;
        } else {
            self.settled = false;
        }
        *glow
    }
}
