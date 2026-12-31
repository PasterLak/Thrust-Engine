use crate::memory::{Memory, Swipe, rolling};
use crate::{Look, UiInput};

const SWIPE: f32 = 8.0;
const LONG_PRESS: f32 = 0.5;
const SLOWING: f32 = 4.0;
const STANDSTILL: f32 = 12.0;

impl Memory {
    pub(crate) fn swipe(&mut self, input: &UiInput, look: &Look) {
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
                let up = pointer[1] > swipe.start[1];
                let way = if up { 1.0 } else { -1.0 };
                swipe.view = rolling(&self.views, self.under, swipe.start, way).unwrap_or(swipe.view);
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
}
