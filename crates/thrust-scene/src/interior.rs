use thrust_core::math::Vec3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Interior {
    pub sky: Vec3,
    pub moon: Vec3,
    pub ambient: Vec3,
    pub exposure: f32,
    pub haze: f32,
    pub vignette: f32,
    pub grain: f32,
    pub saturation: f32,
    pub bloom_floor: f32,
    pub bloom_strength: f32,
    pub beam: Option<usize>,
    pub dust: Vec3,
    pub dust_center: [f32; 2],
    pub specks: f32,
    pub ground_fog: [f32; 2],
    pub heat: Vec3,
    pub heat_size: f32,
    pub chroma: f32,
    pub relief: f32,
    pub adaptation: [f32; 2],
}

impl Default for Interior {
    fn default() -> Self {
        Self {
            sky: Vec3::ZERO,
            moon: Vec3::ZERO,
            ambient: Vec3::ZERO,
            exposure: 1.0,
            haze: 0.0,
            vignette: 0.0,
            grain: 0.0,
            saturation: 1.0,
            bloom_floor: 1.1,
            bloom_strength: 0.12,
            beam: None,
            dust: Vec3::ZERO,
            dust_center: [0.5; 2],
            specks: 0.0,
            ground_fog: [0.0; 2],
            heat: Vec3::ZERO,
            heat_size: 0.0,
            chroma: 0.0,
            relief: 0.02,
            adaptation: [1.0; 2],
        }
    }
}
