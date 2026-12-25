use thrust_core::math::Vec3;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Studio {
    pub sky: Vec3,
    pub ambient: Vec3,
    pub light_direction: Vec3,
    pub light_color: Vec3,
    pub light_angle: f32,
    pub lamps: f32,
    pub exposure: f32,
    pub pit_center: Vec3,
    pub pit_glow: f32,
    pub shadow_glow: f32,
    pub haze: Haze,
    pub beam: Beam,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Haze {
    pub color: Vec3,
    pub height: f32,
    pub density: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Beam {
    pub base: Vec3,
    pub height: f32,
    pub radius: f32,
    pub color: Vec3,
}
