mod forest;
mod patch;
mod rough;

pub use forest::{Forest, ShownPatch};
pub use patch::{GroundVertex, PATCH_INDICES, PATCH_VERTICES, patch_indices};
pub use rough::Rough;

use crate::Globe;
use std::f64::consts::FRAC_PI_2;
use std::sync::Arc;
use thrust_core::math::{DVec3, Vec3};
use thrust_core::world::Place;

pub const SPLIT_REACH: f64 = 2.5;

pub trait Relief: Send + Sync {
    fn height(&self, direction: DVec3, cell: f64) -> f64;
    fn look(&self, direction: DVec3, height: f64, level: f64) -> GroundLook;
    fn highest(&self) -> f64;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundLook {
    pub color: Vec3,
    pub water: f32,
}

#[derive(Clone)]
pub struct Ground {
    pub globe: usize,
    pub relief: Arc<dyn Relief>,
    pub finest: f64,
    pub patches: usize,
}

impl Ground {
    pub fn new(globe: usize, relief: Arc<dyn Relief>) -> Self {
        Self {
            globe,
            relief,
            finest: 1.0,
            patches: 1280,
        }
    }
}

impl Ground {
    pub fn finest_cell(&self, radius: f64) -> f64 {
        let widest = radius * FRAC_PI_2 / 32.0;
        widest / (widest / self.finest).log2().ceil().max(0.0).exp2()
    }

    pub fn above(&self, globe: &Globe, place: Place) -> f64 {
        let way = place - globe.place;
        let turn = globe.turn.as_dquat().normalize().inverse();
        let cell = self.finest_cell(globe.radius);
        let aside = way.x * way.x + way.z * way.z;
        let mut top = globe.radius;
        for _ in 0..3 {
            let up = (top * top - aside).max(0.0).sqrt();
            let direction = turn * DVec3::new(way.x, up, way.z).normalize();
            top = globe.radius + self.relief.height(direction, cell);
        }
        (top * top - aside).max(0.0).sqrt() - way.y
    }
}
