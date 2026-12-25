use crate::fields::Caret;
use crate::ui::{Ui, holds};
use crate::{Look, Pen, Rect, UiInput};
use std::collections::HashMap;
use std::hash::Hash;

const GLOW: f32 = 12.0;
const MOVED: f32 = 1.5;

#[derive(Clone, Copy)]
pub(crate) struct Spot {
    pub id: u64,
    pub place: Rect,
    pub level: u32,
    pub sideways: bool,
    pub scroll: Option<u64>,
}

#[derive(Clone, Copy)]
pub(crate) struct Layer {
    pub id: u64,
    pub place: Rect,
}

#[derive(Default)]
struct Kept<T> {
    value: T,
    seen: bool,
}

#[derive(Default)]
pub(crate) struct Table<T>(HashMap<u64, Kept<T>>);

impl<T: Default> Table<T> {
    pub fn get(&mut self, id: u64) -> &mut T {
        let kept = self.0.entry(id).or_default();
        kept.seen = true;
        &mut kept.value
    }

    fn sweep(&mut self) {
        self.0.retain(|_, kept| std::mem::take(&mut kept.seen));
    }
}

#[derive(Default)]
pub struct Memory {
    pub(crate) spots: Vec<Spot>,
    pub(crate) shown: Vec<Spot>,
    pub(crate) layers: Vec<Layer>,
    pub(crate) below: Vec<Layer>,
    pub(crate) level: u32,
    pub(crate) top_level: u32,
    pub(crate) focus: Option<u64>,
    pub(crate) by_keys: bool,
    pub(crate) accepts: bool,
    pub(crate) grabbed: Option<u64>,
    pub(crate) fresh: bool,
    pub(crate) editing: Option<u64>,
    pub(crate) edited: Option<u64>,
    pub(crate) caret: Caret,
    pub(crate) shift: f32,
    pub(crate) copied: Option<String>,
    pub(crate) glow: Table<f32>,
    pub(crate) heights: Table<f32>,
    pub(crate) scrolls: Table<f32>,
    pub(crate) buffer: String,
    pub(crate) number: String,
    pub(crate) blink: f32,
    pub(crate) tip: Option<(String, Rect)>,
    pub(crate) hover_time: f32,
    pub(crate) hovered: Option<u64>,
    pub(crate) before: Option<u64>,
    was_down: bool,
    pointer: Option<[f32; 2]>,
    settled: bool,
}

pub(crate) fn mark(parent: u64, name: impl Hash) -> u64 {
    use std::hash::{DefaultHasher, Hasher};
    let mut hasher = DefaultHasher::new();
    (parent, name).hash(&mut hasher);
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
        self.begin(input);
        fill(&mut Ui::new(self, pen, look, input, size));
        self.show_tip(pen, look, size);
        self.end(input);
    }

    pub fn focus(&mut self, panel: &str, name: &str) {
        self.focus = Some(mark(mark(0, (panel, "panel")), name));
        self.by_keys = true;
    }

    pub fn takes_text(&self) -> bool {
        self.editing.is_some()
    }

    pub fn copied(&mut self) -> Option<String> {
        self.copied.take()
    }

    pub fn takes_pointer(&self) -> bool {
        let over = |pointer: [f32; 2]| self.layers.iter().any(|layer| holds(layer.place, pointer));
        self.grabbed.is_some() || self.pointer.is_some_and(over)
    }

    pub fn is_settled(&self) -> bool {
        self.settled
    }

    fn begin(&mut self, input: &UiInput) {
        self.fresh = input.down && !self.was_down;
        if self.fresh {
            (self.grabbed, self.editing) = (None, None);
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
        if self.editing.is_none() && (input.step != [0; 2] || input.accept) {
            let was = std::mem::replace(&mut self.by_keys, true);
            if was || self.focus.is_none() {
                self.walk(input.step);
            }
        }
        std::mem::swap(&mut self.spots, &mut self.shown);
        std::mem::swap(&mut self.layers, &mut self.below);
        (self.top_level, self.level) = (self.level, 0);
        self.spots.clear();
        self.layers.clear();
        (self.before, self.hovered) = (self.hovered, None);
        self.settled = true;
    }

    fn end(&mut self, input: &UiInput) {
        if !input.down {
            self.grabbed = None;
        }
        self.was_down = input.down;
        self.edited = self.edited.filter(|_| self.editing.is_some());
        if self.hovered == self.before && self.hovered.is_some() {
            self.hover_time += input.delta;
        } else {
            self.hover_time = 0.0;
        }
        self.glow.sweep();
        self.heights.sweep();
        self.scrolls.sweep();
        let known = |wanted: Option<u64>| {
            let mut spots = self.spots.iter().filter(|spot| spot.level == self.level);
            wanted.filter(|id| spots.any(|spot| spot.id == *id))
        };
        (self.editing, self.focus) = (known(self.editing), known(self.focus));
        if self.focus.is_none() && self.by_keys {
            self.walk([0; 2]);
        }
    }

    fn walk(&mut self, step: [i32; 2]) {
        let mut spots = self.spots.iter().filter(|spot| spot.level == self.level);
        let Some(now) = spots.clone().find(|spot| Some(spot.id) == self.focus) else {
            self.focus = spots.next().map(|spot| spot.id);
            return;
        };
        let axis = usize::from(step[1] != 0);
        if step[axis] == 0 || axis == 0 && now.sideways {
            return;
        }
        let way = step[axis] as f32;
        let middle = |place: Rect, axis: usize| place[axis] + place[axis + 2] * 0.5;
        let across = |place: Rect| {
            let other = 1 - axis;
            let after = place[other] - (now.place[other] + now.place[other + 2]);
            let before = now.place[other] - (place[other] + place[other + 2]);
            after.max(before).max(0.0)
        };
        let along = |place: Rect| (middle(place, axis) - middle(now.place, axis)) * way;
        let ahead = spots.clone().filter(|spot| along(spot.place) > 1.0);
        let score = |spot: &&Spot| along(spot.place) + across(spot.place) * 3.0;
        let nearest = ahead.min_by(|a, b| score(a).total_cmp(&score(b)));
        let around = || {
            let ends = spots.filter(|_| axis == 1);
            ends.min_by(|a, b| {
                let score = |spot: &Spot| along(spot.place) + across(spot.place) * 0.01;
                score(a).total_cmp(&score(b))
            })
        };
        self.focus = nearest.or_else(around).map_or(self.focus, |spot| Some(spot.id));
    }

    pub(crate) fn unsettle(&mut self) {
        self.settled = false;
    }

    pub(crate) fn glow(&mut self, id: u64, lit: bool, delta: f32) -> f32 {
        let glow = self.glow.get(id);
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
