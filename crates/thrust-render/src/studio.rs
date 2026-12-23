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
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct StudioData {
    sky: Vec3,
    pit_glow: f32,
    ambient: Vec3,
    spare: f32,
    pit_center: Vec3,
    exposure: f32,
    shadow_glow: f32,
    enabled: u32,
    padding: [u32; 2],
}

impl Studio {
    pub(crate) fn apply(&self, data: &mut FrameData) {
        data.studio = StudioData {
            sky: self.sky,
            pit_glow: self.pit_glow,
            ambient: self.ambient,
            spare: 0.0,
            pit_center: self.pit_center,
            exposure: self.exposure,
            shadow_glow: self.shadow_glow,
            enabled: 1,
            padding: [0; 2],
        };
        data.light_direction = self.light_direction;
        data.light_color = self.light_color;
        data.light_angle = self.light_angle;
        data.night = self.lamps;
    }
}
