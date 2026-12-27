use crate::backend::{Backend, Filter, Pixels, TextureLayout};
use crate::sky::luminance;
use std::f32::consts::PI;
use thrust_asset::Backdrop;
use thrust_core::math::{Quat, Vec2, Vec3, vec3};
use thrust_core::{Error, Result, bytemuck};
use thrust_scene::Sky;

const SKY_SIDE: f32 = 90.0;
const SUMMED_SIDE: u32 = 32;

pub(crate) struct Shown<B: Backend> {
    pub texture: B::Texture,
    side: u32,
    light: [Vec3; 4],
    sun: Option<(Vec3, Vec3)>,
    pub turn: f32,
    pub strength: f32,
}

fn unpack(code: u32) -> Vec3 {
    let part = |shift: u32| (code >> shift & 511) as f32;
    vec3(part(0), part(9), part(18)) * 2f32.powi((code >> 27) as i32 - 24)
}

fn unfold(place: Vec2) -> Vec3 {
    let p = place * 2.0 - 1.0;
    let up = 1.0 - p.x.abs() - p.y.abs();
    let back = f32::max(-up, 0.0);
    vec3(p.x - back.copysign(p.x), up, p.y - back.copysign(p.y)).normalize()
}

fn summed(backdrop: &Backdrop) -> [Vec3; 4] {
    let (mut side, mut start) = (backdrop.side, 0);
    for _ in 1..backdrop.mips {
        if side <= SUMMED_SIDE {
            break;
        }
        start += (side * side) as usize;
        side /= 2;
    }
    let texels = &backdrop.texels[start..start + (side * side) as usize];
    let (mut total, mut slope, mut area) = (Vec3::ZERO, [Vec3::ZERO; 3], 0.0);
    for (index, code) in texels.iter().enumerate() {
        let index = index as u32;
        let place = Vec2::new((index % side) as f32 + 0.5, (index / side) as f32 + 0.5);
        let direction = unfold(place / side as f32);
        let weight = direction.abs().element_sum().powi(3);
        let color = unpack(*code) * weight;
        total += color;
        for (axis, sum) in slope.iter_mut().enumerate() {
            *sum += color * direction[axis];
        }
        area += weight;
    }
    let [x, y, z] = slope.map(|sum| sum * (2.0 / area));
    [total / area, x, y, z]
}

impl<B: Backend> Shown<B> {
    pub fn new(device: &B, backdrop: &Backdrop) -> Result<Self> {
        let texels = (0..backdrop.mips).map(|mip| (backdrop.side as usize >> mip).pow(2));
        if backdrop.mips == 0 || texels.sum::<usize>() != backdrop.texels.len() {
            return Err(Error::new("raster.backdrop", "the backdrop has missing texels"));
        }
        if backdrop.side > device.limits().largest_texture {
            return Err(Error::new("raster.limit", "the backdrop is too large"));
        }
        let texture = device.texture(TextureLayout {
            levels: backdrop.mips,
            ..TextureLayout::plain(
                Pixels::Bright,
                [backdrop.side; 2],
                Filter::Smooth,
                Some(bytemuck::cast_slice(&backdrop.texels)),
            )
        })?;
        Ok(Self {
            texture,
            side: backdrop.side,
            light: summed(backdrop),
            sun: backdrop.sun.map(|sun| (sun.direction, sun.irradiance / PI)),
            turn: 0.0,
            strength: 1.0,
        })
    }

    pub fn ambient(&self) -> [Vec3; 4] {
        let (sin, cos) = self.turn.sin_cos();
        let [mean, x, y, z] = self.light.map(|color| color * self.strength);
        [mean, x * cos + z * sin, y, z * cos - x * sin]
    }

    pub fn average(&self) -> f32 {
        luminance(self.light[0]) * self.strength
    }

    pub fn shine(&self, sky: Sky) -> Sky {
        let (toward, color) = self.sun.unwrap_or((Vec3::Y, Vec3::ZERO));
        let toward = Quat::from_rotation_y(self.turn) * toward;
        Sky {
            light: toward,
            sun: toward,
            light_color: color * self.strength,
            night: 0.0,
            ..sky
        }
    }

    pub fn place(&self) -> [f32; 4] {
        let (sin, cos) = self.turn.sin_cos();
        let shift = (self.side as f32 / SKY_SIDE).log2().max(0.0);
        [cos, sin, self.strength, shift + 1.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn even(code: u32) -> Backdrop {
        let (side, mips) = (16u32, 3);
        let count = (0..mips).map(|mip| (side >> mip).pow(2) as usize).sum();
        Backdrop {
            side,
            mips,
            texels: vec![code; count],
            sun: None,
        }
    }

    #[test]
    fn an_even_backdrop_lights_every_side_the_same() {
        let one = 256 | 256 << 9 | 256 << 18 | 16 << 27;
        assert_eq!(unpack(one), Vec3::ONE);
        let [mean, slopes @ ..] = summed(&even(one));
        assert!((mean - Vec3::ONE).abs().max_element() < 1e-4);
        assert!(slopes.iter().all(|slope| slope.abs().max_element() < 1e-4));
    }

    #[test]
    fn unfolding_covers_the_whole_sphere() {
        let center = unfold(Vec2::splat(0.5));
        assert!((center - Vec3::Y).length() < 1e-6);
        assert!((unfold(Vec2::splat(1.0)) - Vec3::NEG_Y).length() < 1e-5);
    }
}
