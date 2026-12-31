use crate::cascades::Volume;
use thrust_core::math::{Affine3A, Vec3};
use thrust_scene::{Instance, Motion, SceneDesc, Visibility};

const KEPT: usize = 16;
const STEP: f32 = 0.05;
const SLACK: f32 = 0.02;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Bounds {
    pub low: Vec3,
    pub high: Vec3,
}

impl Bounds {
    pub const EMPTY: Self = Self {
        low: Vec3::INFINITY,
        high: Vec3::NEG_INFINITY,
    };

    pub fn shift(&mut self, way: Vec3) {
        self.low -= way;
        self.high -= way;
    }

    pub fn hold(&mut self, point: Vec3) {
        self.low = self.low.min(point);
        self.high = self.high.max(point);
    }

    pub fn corners(&self) -> [Vec3; 8] {
        std::array::from_fn(|index| {
            let part = |bit: usize| if index & bit != 0 { 1.0 } else { 0.0 };
            self.low + (self.high - self.low) * Vec3::new(part(1), part(2), part(4))
        })
    }

    pub fn moved(&self, transform: &Affine3A) -> Self {
        let mut moved = Self::EMPTY;
        for corner in self.corners() {
            moved.hold(transform.transform_point3(corner));
        }
        moved
    }

    pub fn meets(&self, other: &Self) -> bool {
        self.low.cmple(other.high).all() && other.low.cmple(self.high).all()
    }
}

pub(crate) const UNIT: Bounds = Bounds {
    low: Vec3::splat(-0.5),
    high: Vec3::splat(0.5),
};

#[derive(Default)]
pub(crate) struct Floors {
    tops: Vec<Bounds>,
    known: Vec<([i32; 3], f32)>,
    turn: usize,
}

pub(crate) fn still(instance: &Instance) -> bool {
    instance.motion == Motion::Still && instance.visibility == Visibility::Solid
}

impl Floors {
    pub fn new(desc: &SceneDesc, bounds: impl Fn(usize) -> Bounds) -> Self {
        let solid = desc.instances.iter().filter(|instance| still(instance));
        let moved = solid.map(|instance| bounds(instance.mesh.0).moved(&instance.transform));
        Self {
            tops: moved.filter(|bounds| bounds.low.x <= bounds.high.x).collect(),
            known: Vec::with_capacity(KEPT),
            turn: 0,
        }
    }

    pub fn shift(&mut self, way: Vec3) {
        for bounds in &mut self.tops {
            bounds.shift(way);
        }
        self.known.clear();
        self.turn = 0;
    }

    pub fn below(&mut self, place: Vec3) -> f32 {
        let key = (place / STEP).floor().as_ivec3().to_array();
        if let Some((_, height)) = self.known.iter().find(|(known, _)| *known == key) {
            return *height;
        }
        let under = self.tops.iter().filter(|bounds| {
            bounds.high.y <= place.y + SLACK
                && (bounds.low.x..=bounds.high.x).contains(&place.x)
                && (bounds.low.z..=bounds.high.z).contains(&place.z)
        });
        let height = under
            .map(|bounds| bounds.high.y)
            .fold(f32::NEG_INFINITY, f32::max);
        if self.known.len() < KEPT {
            self.known.push((key, height));
        } else {
            self.known[self.turn] = (key, height);
            self.turn = (self.turn + 1) % KEPT;
        }
        height
    }
}

pub(crate) fn seen(volume: &Volume, bounds: &Bounds) -> bool {
    let center = (bounds.low + bounds.high) * 0.5;
    volume.touches(center, center.distance(bounds.high))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_highest_floor_below_a_place_counts() {
        let slab = |low: f32, high: f32, half: f32| Bounds {
            low: Vec3::new(-half, low, -half),
            high: Vec3::new(half, high, half),
        };
        let mut floors = Floors {
            tops: vec![slab(-1.0, 0.0, 9.0), slab(0.0, 0.8, 1.0), slab(3.0, 3.2, 9.0)],
            ..Floors::default()
        };
        assert_eq!(floors.below(Vec3::new(0.5, 2.0, 0.0)), 0.8);
        assert_eq!(floors.below(Vec3::new(4.0, 2.0, 0.0)), 0.0);
        assert_eq!(floors.below(Vec3::new(4.0, -2.0, 0.0)), f32::NEG_INFINITY);
        for step in 0..40 {
            let place = Vec3::new(step as f32 * 0.2, 2.0, 0.0);
            let height = if step <= 5 { 0.8 } else { 0.0 };
            assert_eq!(floors.below(place), height, "{step}");
        }
        assert_eq!(floors.known.len(), KEPT);
    }
}
