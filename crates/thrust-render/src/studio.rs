use crate::frame::FrameData;
use crate::{OwnAir, Studio};
use thrust_core::bytemuck::{Pod, Zeroable};
use thrust_core::math::Vec3;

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

pub(crate) fn plain(sky: Vec3, ambient: Vec3, exposure: f32) -> StudioData {
    StudioData {
        sky,
        ambient,
        exposure,
        ..StudioData::zeroed()
    }
}

pub(crate) fn breathe(air: &OwnAir, data: &mut FrameData) {
    data.studio = StudioData {
        pit_glow: air.haze,
        haze_density: air.density,
        ..plain(air.color, air.ambient, air.exposure)
    };
    let sky = air.sky();
    data.light_direction = sky.light;
    data.sun_direction = sky.sun;
    data.moon_direction = sky.moon;
    data.light_color = sky.light_color;
    data.light_angle = sky.light_angle;
    data.night = sky.night;
    data.cloud_cover = 0.0;
    data.aurora = 0.0;
    data.rainbow = 0.0;
}

pub(crate) fn apply(studio: &Studio, data: &mut FrameData) {
    data.studio = StudioData {
        sky: studio.sky,
        pit_glow: studio.pit_glow,
        ambient: studio.ambient,
        haze_density: studio.haze.density,
        pit_center: studio.pit_center,
        exposure: studio.exposure,
        haze_color: studio.haze.color,
        haze_height: studio.haze.height,
        beam_base: studio.beam.base,
        beam_radius: studio.beam.radius,
        beam_color: studio.beam.color,
        beam_height: studio.beam.height,
        shadow_glow: studio.shadow_glow,
        padding: [0; 3],
    };
    data.light_direction = studio.light_direction;
    data.light_color = studio.light_color;
    data.light_angle = studio.light_angle;
    data.night = studio.lamps;
}
