use std::f32::consts::{FRAC_PI_2, PI};
use thrust_core::math::Vec3;

const STEPS: usize = 64;
const RADIUS: f32 = 0.0875;
pub(super) const SOUND_SPEED: f32 = 343.0;
pub(super) const SHADOW_EDGE: f32 = SOUND_SPEED / (PI * RADIUS);
const REAR_LOSS: f32 = 0.45;

pub(super) struct Ears {
    table: [[f32; 2]; STEPS + 2],
}

#[derive(Clone, Copy, Default)]
pub(super) struct Ear {
    pub delay: f32,
    pub treble: f32,
}

#[derive(Clone, Copy)]
pub(super) struct Shape {
    pub notch: f32,
    pub depth: f32,
    pub rear: f32,
}

impl Ears {
    pub fn new() -> Self {
        Self {
            table: std::array::from_fn(|index| {
                let toward = (index as f32 / STEPS as f32 * 2.0 - 1.0).min(1.0);
                let angle = toward.acos();
                let path = if toward > 0.0 {
                    1.0 - toward
                } else {
                    1.0 + angle - FRAC_PI_2
                };
                let treble = 1.05 + 0.95 * (angle * 1.2).cos();
                [path * RADIUS / SOUND_SPEED, treble]
            }),
        }
    }

    pub fn hear(&self, toward: f32) -> Ear {
        let place = (toward.clamp(-1.0, 1.0) + 1.0) * 0.5 * STEPS as f32;
        let index = place as usize;
        let share = place - index as f32;
        let [from, to] = [self.table[index], self.table[index + 1]];
        let [delay, treble] = [0, 1].map(|part| from[part] + (to[part] - from[part]) * share);
        Ear { delay, treble }
    }

    pub fn pair(&self, way: Vec3) -> [Ear; 2] {
        [self.hear(-way.x), self.hear(way.x)]
    }
}

impl Shape {
    pub fn of(way: Vec3) -> Self {
        let up = way.y.clamp(-1.0, 1.0);
        Self {
            notch: 8000.0 * (up * 0.6).exp2(),
            depth: 0.6 * (1.0 - up.max(0.0).powi(2)) - 0.15 * up.min(0.0),
            rear: 1.0 - REAR_LOSS * way.z.clamp(0.0, 1.0),
        }
    }
}
