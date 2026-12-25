use thrust_core::math::Vec3;
use thrust_core::world::Shift;
use thrust_spatial::{Aabb, Bvh, Ray};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    pub absorb: [f32; 2],
    pub pass: f32,
    pub cutoff: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub distance: f32,
    pub material: Material,
}

pub trait Walls {
    fn ray(&self, from: Vec3, way: Vec3, limit: f32) -> Option<Hit>;
}

pub struct Boxes {
    boxes: Vec<(Aabb, Material)>,
    tree: Bvh,
    moved: Vec3,
}

impl Material {
    pub const STONE: Self = Self::new([0.04, 0.06], 0.05, 250.0);
    pub const BRICK: Self = Self::new([0.03, 0.06], 0.07, 300.0);
    pub const PLASTER: Self = Self::new([0.12, 0.08], 0.14, 450.0);
    pub const WOOD: Self = Self::new([0.15, 0.10], 0.18, 600.0);
    pub const GLASS: Self = Self::new([0.18, 0.04], 0.16, 900.0);
    pub const CLOTH: Self = Self::new([0.10, 0.60], 0.80, 3500.0);
    pub const GRASS: Self = Self::new([0.20, 0.65], 0.02, 200.0);
    pub const SNOW: Self = Self::new([0.45, 0.90], 0.05, 200.0);

    pub const fn new(absorb: [f32; 2], pass: f32, cutoff: f32) -> Self {
        Self { absorb, pass, cutoff }
    }
}

impl Walls for () {
    fn ray(&self, _: Vec3, _: Vec3, _: f32) -> Option<Hit> {
        None
    }
}

impl<F: Fn(Vec3, Vec3, f32) -> Option<Hit>> Walls for F {
    fn ray(&self, from: Vec3, way: Vec3, limit: f32) -> Option<Hit> {
        self(from, way, limit)
    }
}

impl Boxes {
    pub fn new(boxes: Vec<(Aabb, Material)>) -> Self {
        let bounds: Vec<_> = boxes.iter().map(|(bounds, _)| *bounds).collect();
        Self {
            boxes,
            tree: Bvh::build(&bounds),
            moved: Vec3::ZERO,
        }
    }

    pub fn shift(&mut self, shift: Shift) {
        self.moved += shift.meters();
    }
}

impl Walls for Boxes {
    fn ray(&self, from: Vec3, way: Vec3, limit: f32) -> Option<Hit> {
        let ray = Ray::new(from + self.moved, way);
        let hit = self.tree.raycast(&ray, limit, |item, limit| {
            ray.enter(&self.boxes[item as usize].0, limit)
        })?;
        Some(Hit {
            distance: hit.distance,
            material: self.boxes[hit.item as usize].1,
        })
    }
}
