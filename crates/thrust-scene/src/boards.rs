use thrust_core::math::{Affine3A, Vec3};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Board {
    pub transform: Affine3A,
    pub size: [f32; 2],
    pub opacity: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Film {
    pub eye: Vec3,
    pub forward: Vec3,
    pub up: Vec3,
    pub vertical_fov: f32,
    pub size: [u32; 2],
}

impl Default for Board {
    fn default() -> Self {
        Self {
            transform: Affine3A::IDENTITY,
            size: [1.0; 2],
            opacity: 1.0,
        }
    }
}
