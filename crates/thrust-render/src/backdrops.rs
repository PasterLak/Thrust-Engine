use crate::frame::FrameData;
use crate::targets::SKY_SIZE;
use std::f32::consts::PI;
use thrust_asset::{Backdrop, BackdropSun};
use thrust_core::Result;
use thrust_core::bytemuck::cast_slice;
use thrust_core::math::{Quat, Vec2, Vec3};
use thrust_gpu::{Format, Gpu, ImageDesc, ImageId};

pub(crate) const NO_BACKDROP: u32 = u32::MAX;
const HALF_MIP: f32 = 0.5;
const LEVEL_SHIFT: f32 = 1.585;

pub(crate) struct Shown {
    image: ImageId,
    side: u32,
    sun: Option<BackdropSun>,
    pub turn: f32,
    pub strength: f32,
}

impl Shown {
    pub fn new(gpu: &mut Gpu, backdrop: &Backdrop) -> Result<Self> {
        let desc = ImageDesc {
            width: backdrop.side,
            height: backdrop.side,
            mips: backdrop.mips,
            format: Format::Rgb9e5,
        };
        Ok(Self {
            image: gpu.create_picture(desc, cast_slice(&backdrop.texels))?,
            side: backdrop.side,
            sun: backdrop.sun,
            turn: 0.0,
            strength: 1.0,
        })
    }

    pub fn release(self, gpu: &mut Gpu) {
        gpu.retire_image(self.image);
    }

    pub fn apply(&self, data: &mut FrameData) {
        data.backdrop = self.image.slot();
        data.backdrop_turn = Vec2::from_angle(self.turn);
        data.backdrop_level = (self.side as f32 / SKY_SIZE as f32).log2() + LEVEL_SHIFT - HALF_MIP;
        data.backdrop_strength = self.strength;
        let (direction, light, angle) = match self.sun {
            Some(sun) => (sun.direction, sun.irradiance / PI, sun.angle),
            None => (Vec3::Y, Vec3::ZERO, data.light_angle),
        };
        data.light_direction = Quat::from_rotation_y(self.turn) * direction;
        data.sun_direction = data.light_direction;
        data.light_color = light * self.strength;
        data.light_angle = angle;
        data.night = 0.0;
        data.cloud_cover = 0.0;
        data.aurora = 0.0;
    }
}
