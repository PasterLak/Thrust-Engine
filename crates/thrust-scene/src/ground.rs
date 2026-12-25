mod forest;
mod patch;
mod rough;

pub use forest::{Forest, ShownPatch};
pub use patch::{GroundVertex, PATCH_INDICES, PATCH_VERTICES, patch_indices};
pub use rough::Rough;

use std::sync::Arc;
use thrust_core::math::{DVec3, Vec3};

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
