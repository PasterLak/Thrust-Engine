use crate::frame::FrameData;
use thrust_core::bytemuck::{Pod, Zeroable};
use thrust_core::math::Vec3;

#[derive(Clone, Copy, Debug, PartialEq)]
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

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct StudioData {
    sky: Vec3,
    pit_glow: f32,
    ambient: Vec3,
    haze_density: f32,
    pit_center: Vec3,
    exposure: f32,
    haze_color: Vec3,
    haze_height: f32,
    beam_base: Vec3,
    beam_radius: f32,
    beam_color: Vec3,
    beam_height: f32,
    shadow_glow: f32,
    padding: [u32; 3],
}

impl Studio {
    pub(crate) fn apply(&self, data: &mut FrameData) {
        data.studio = StudioData {
            sky: self.sky,
            pit_glow: self.pit_glow,
            ambient: self.ambient,
            haze_density: self.haze.density,
            pit_center: self.pit_center,
            exposure: self.exposure,
            haze_color: self.haze.color,
            haze_height: self.haze.height,
            beam_base: self.beam.base,
            beam_radius: self.beam.radius,
            beam_color: self.beam.color,
            beam_height: self.beam.height,
            shadow_glow: self.shadow_glow,
            padding: [0; 3],
        };
        data.light_direction = self.light_direction;
        data.light_color = self.light_color;
        data.light_angle = self.light_angle;
        data.night = self.lamps;
    }
}
