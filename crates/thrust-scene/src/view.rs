use thrust_core::Eye;
use thrust_core::math::Vec3;

#[derive(Clone, Copy)]
pub struct View {
    pub eye: Vec3,
    pub forward: Vec3,
    pub vertical_fov: f32,
    pub time: f32,
    pub delta: f32,
    pub reset: bool,
    pub debug: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Eyes<'a> {
    pub eyes: &'a [Eye],
    pub time: f32,
    pub delta: f32,
    pub reset: bool,
}
