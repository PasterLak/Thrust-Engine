use crate::fields::Writing;
use crate::popups::List;
use crate::texts::Texts;
use crate::ui::{Seen, Ui, holds};
use crate::{Look, Pen, PictureId, Rect, UiInput};
use std::hash::{Hash, Hasher};
use thrust_core::{QuickHasher, QuickMap};

const GLOW: f32 = 12.0;
const MOVED: f32 = 1.5;
const SWIPE: f32 = 8.0;
const LONG_PRESS: f32 = 0.5;
const TWICE: f32 = 0.35;
const SWEEP: u32 = 64;
const SLOWING: f32 = 4.0;
const STANDSTILL: f32 = 12.0;
pub(crate) const EVERYTHING: u64 = u64::MAX;
pub(crate) const NOTHING: u64 = u64::MAX;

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

#[derive(Clone, Copy)]
pub(crate) struct View {
    pub id: u64,
    pub layer: u64,
    pub place: Rect,
}

#[derive(Default)]
struct Kept<T> {
    value: T,
    frame: u32,
}

pub(crate) struct Table<T>(QuickMap<u64, Kept<T>>);

impl<T> Default for Table<T> {
    fn default() -> Self {
        Self(QuickMap::default())
    }
}

impl<T: Default> Table<T> {
    pub fn get(&mut self, id: u64, frame: u32) -> &mut T {
        let kept = self.0.entry(id).or_default();
        if frame.wrapping_sub(kept.frame) > 1 {
            kept.value = T::default();
        }
        kept.frame = frame;
        &mut kept.value
    }

    pub fn known(&self, id: u64) -> bool {
        self.0.contains_key(&id)
    }

    pub fn sweep(&mut self, frame: u32) {
        self.0.retain(|_, kept| frame.wrapping_sub(kept.frame) <= 1);
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Swipe {
    view: u64,
    start: [f32; 2],
    last: f32,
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
    pub(crate) level: u32,
    pub(crate) top_level: u32,
    pub(crate) under: u64,
    pub(crate) wheel: Option<u64>,
    pub(crate) swipe: Option<Swipe>,
    pub(crate) pushed: f32,
    pub(crate) fling: Option<(u64, f32)>,
    pub(crate) focus: Option<u64>,
    pub(crate) wanted: Option<u64>,
    rested: Vec<Option<u64>>,
    pub(crate) by_keys: bool,
    pub(crate) accepts: bool,
    pub(crate) backed: bool,
    pub(crate) grabbed: Option<u64>,
    pub(crate) grabbed_at: [f32; 2],
    pub(crate) fresh: bool,
    pub(crate) second: bool,
    pub(crate) twice: bool,
    held_time: f32,
    since_press: f32,
    pressed_at: [f32; 2],
    pub(crate) carried: Option<Carried>,
    pub(crate) writing: Writing,
    pub(crate) glow: Table<f32>,
    pub(crate) heights: Table<f32>,
    pub(crate) scrolls: Table<[f32; 2]>,
    pub(crate) moved: Table<[f32; 2]>,
    pub(crate) opened: Table<bool>,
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
    settled: bool,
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
        self.begin(input, look);
        let mut ui = Ui::new(self, pen, look, input, size);
        fill(&mut ui);
        ui.show_list();
        ui.show_carried();
        ui.show_tip();
        self.end(input);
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
        self.fresh = input.down && !self.was_down;
        self.second = input.second && !self.was_second;
        self.since_press += input.delta;
        let near = input.pointer.is_some_and(|pointer| {
            let away = [0, 1].map(|axis| (pointer[axis] - self.pressed_at[axis]).abs());
            away[0].max(away[1]) < look.px(SWIPE)
        });
        self.twice = self.fresh && near && self.since_press < TWICE;
        self.writing.left = None;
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
        if input.tab != 0 {
            self.writing.left = self.writing.id.take().or(self.writing.left);
            self.by_keys = true;
            self.next_spot(input.tab);
        } else if self.writing.id.is_none() && (input.step != [0; 2] || input.accept) {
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
        let mut views = self.views.iter().rev();
        self.wheel = views
            .find(|view| view.layer == self.under && over(view.place))
            .map(|view| view.id);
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
        self.list.alive = false;
        self.tip_near = None;
    }

    fn swipe(&mut self, input: &UiInput, look: &Look) {
        self.pushed = 0.0;
        if let Some(pointer) = input.pointer.filter(|_| input.finger && self.fresh) {
            self.swipe = self.wheel.map(|view| Swipe {
                view,
                start: pointer,
                last: pointer[1],
                active: false,
            });
        }
        if input.finger && input.down {
            self.held_time += input.delta;
        }
        let far = look.px(SWIPE);
        if let (Some(swipe), Some(pointer)) = (&mut self.swipe, input.pointer) {
            let way = [0, 1].map(|axis| (pointer[axis] - swipe.start[axis]).abs());
            if !swipe.active && way[1] > far && way[1] >= way[0] {
                swipe.active = true;
                self.grabbed = None;
            } else if !swipe.active && way[0] > far {
                self.swipe = None;
            }
        }
        if let (Some(swipe), Some(pointer)) = (&mut self.swipe, input.pointer)
            && swipe.active
        {
            self.pushed = pointer[1] - std::mem::replace(&mut swipe.last, pointer[1]);
            if input.down {
                let speed = self.pushed / input.delta.max(1e-3);
                let before = self.fling.map_or(speed, |(_, speed)| speed);
                self.fling = Some((swipe.view, before + (speed - before) * 0.4));
            }
        }
        let still = self.swipe.is_none_or(|swipe| !swipe.active);
        if input.finger && input.down && still && self.grabbed.is_some() && self.held_time > LONG_PRESS {
            let near = input.pointer.is_some_and(|pointer| {
                let away = [0, 1].map(|axis| (pointer[axis] - self.grabbed_at[axis]).abs());
                away[0].max(away[1]) < far
            });
            let before = self.held_time - input.delta <= LONG_PRESS;
            self.second |= near && before;
        }
        if !input.down {
            self.swipe = None;
        }
    }

    pub(crate) fn pushes(&mut self, view: u64, input: &UiInput) -> f32 {
        if self.swipe.is_some_and(|swipe| swipe.active && swipe.view == view) {
            return -self.pushed;
        }
        match self.fling {
            Some((thrown, speed)) if thrown == view && !input.down => {
                let left = speed * (-SLOWING * input.delta).exp();
                self.fling = (left.abs() > STANDSTILL).then_some((view, left));
                self.settled = false;
                -speed * input.delta
            }
            _ => 0.0,
        }
    }

    pub(crate) fn may_swipe(&self) -> bool {
        self.swipe.is_some()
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
            self.moved.sweep(self.frame);
            self.opened.sweep(self.frame);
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

    pub(crate) fn unsettle(&mut self) {
        self.settled = false;
    }

    pub(crate) fn glow(&mut self, id: u64, lit: bool, delta: f32) -> f32 {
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
