use std::f32::consts::{PI, TAU};
use std::path::Path;
use thrust_core::math::{Vec2, Vec3, vec2, vec3};
use thrust_core::{Error, Result};

const LARGEST_SIDE: u32 = 2048;
const SUN_CONE: f32 = 0.05;
const RING_CONE: f32 = 0.08;
const SUN_SHARE: f32 = 0.1;
const LUMINANCE: Vec3 = vec3(0.2126, 0.7152, 0.0722);

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BackdropSun {
    pub direction: Vec3,
    pub irradiance: Vec3,
    pub angle: f32,
}

#[derive(Clone)]
pub struct Backdrop {
    pub side: u32,
    pub mips: u32,
    pub texels: Vec<u32>,
    pub sun: Option<BackdropSun>,
}

struct Panorama {
    size: [usize; 2],
    pixels: Vec<Vec3>,
}

impl Backdrop {
    pub fn direction(place: Vec2) -> Vec3 {
        let p = place * 2.0 - 1.0;
        let up = 1.0 - p.x.abs() - p.y.abs();
        let back = f32::max(-up, 0.0);
        vec3(p.x - back.copysign(p.x), up, p.y - back.copysign(p.y)).normalize()
    }

    pub fn color(packed: u32) -> Vec3 {
        let part = |shift: u32| (packed >> shift & 511) as f32;
        vec3(part(0), part(9), part(18)) * 2f32.powi((packed >> 27) as i32 - 24)
    }

    pub fn load(path: &Path) -> Result<Self> {
        let bytes = std::fs::read(path).map_err(Error::wrap("asset.backdrop", path.display()))?;
        let picture = image::load_from_memory_with_format(&bytes, image::ImageFormat::Hdr)
            .map_err(Error::wrap("asset.backdrop", path.display()))?
            .into_rgb32f();
        let (width, height) = picture.dimensions();
        let pixels = picture.pixels().map(|pixel| Vec3::from_array(pixel.0)).collect();
        Self::from_panorama([width, height], pixels)
    }

    pub fn from_panorama(size: [u32; 2], mut pixels: Vec<Vec3>) -> Result<Self> {
        let size = size.map(|side| side as usize);
        if size[0] < 8 || size[1] < 4 || pixels.len() != size[0] * size[1] {
            return Err(Error::new(
                "asset.backdrop",
                format!("{} pixels do not make a panorama of {size:?}", pixels.len()),
            ));
        }
        for pixel in &mut pixels {
            *pixel = if pixel.is_finite() {
                pixel.max(Vec3::ZERO)
            } else {
                Vec3::ZERO
            };
        }
        let mut panorama = Panorama { size, pixels };
        let sun = panorama.take_sun();
        let side = (size[0] as u32 / 2).next_power_of_two().clamp(16, LARGEST_SIDE);
        let mips = side.ilog2() - 1;
        let mut level = panorama.fold(side as usize);
        let mut texels = Vec::with_capacity(level.len() * 4 / 3 + 4);
        for mip in 0..mips {
            texels.extend(level.iter().map(|color| pack(*color)));
            level = halve(&level, side as usize >> mip);
        }
        Ok(Self {
            side,
            mips,
            texels,
            sun,
        })
    }
}

impl Panorama {
    fn direction(&self, x: f32, y: f32) -> Vec3 {
        let turn = (x / self.size[0] as f32 - 0.5) * TAU;
        let rise = (0.5 - y / self.size[1] as f32) * PI;
        vec3(turn.sin() * rise.cos(), rise.sin(), -turn.cos() * rise.cos())
    }

    fn sample(&self, direction: Vec3) -> Vec3 {
        let [width, height] = self.size;
        let turn = direction.x.atan2(-direction.z);
        let x = (turn / TAU + 0.5) * width as f32 - 0.5;
        let y = (0.5 - direction.y.clamp(-1.0, 1.0).asin() / PI) * height as f32 - 0.5;
        let (left, top) = (x.floor(), y.floor());
        let share = vec2(x - left, y - top);
        let row = |shift: i32| (top as i32 + shift).clamp(0, height as i32 - 1) as usize * width;
        let column = |shift: i32| (left as i32 + shift).rem_euclid(width as i32) as usize;
        let [first, second] = [0, 1].map(|shift| {
            let row = row(shift);
            self.pixels[row + column(0)].lerp(self.pixels[row + column(1)], share.x)
        });
        first.lerp(second, share.y)
    }

    fn cone(&self, middle: Vec3, angle: f32) -> impl Iterator<Item = (usize, f32, f32)> {
        let [width, height] = self.size;
        let rise = middle.y.clamp(-1.0, 1.0).asin();
        let row = move |rise: f32| ((0.5 - rise / PI) * height as f32) as usize;
        let rows = row((rise + angle).min(PI * 0.5))..(row((rise - angle).max(-PI * 0.5)) + 1).min(height);
        let area = TAU / width as f32 * PI / height as f32;
        rows.flat_map(move |y| (0..width).map(move |x| (x, y)))
            .filter_map(move |(x, y)| {
                let direction = self.direction(x as f32 + 0.5, y as f32 + 0.5);
                let away = direction.dot(middle).clamp(-1.0, 1.0).acos();
                let solid = area * (1.0 - direction.y * direction.y).max(0.0).sqrt();
                (away < angle).then_some((y * width + x, away, solid))
            })
    }

    fn take_sun(&mut self) -> Option<BackdropSun> {
        let [width, height] = self.size;
        let bright = |color: &Vec3| color.dot(LUMINANCE);
        let peak = (0..self.pixels.len())
            .max_by(|a, b| bright(&self.pixels[*a]).total_cmp(&bright(&self.pixels[*b])))?;
        let place = |index: usize| self.direction((index % width) as f32 + 0.5, (index / width) as f32 + 0.5);
        let half = bright(&self.pixels[peak]) * 0.5;
        let middle = self
            .cone(place(peak), RING_CONE)
            .filter(|(index, _, _)| bright(&self.pixels[*index]) > half)
            .map(|(index, _, solid)| place(index) * solid)
            .sum::<Vec3>()
            .normalize_or(place(peak));
        let (mut ring, mut ring_solid) = (Vec3::ZERO, 0.0);
        for (index, away, solid) in self.cone(middle, RING_CONE) {
            if away > SUN_CONE {
                ring += self.pixels[index] * solid;
                ring_solid += solid;
            }
        }
        let base = ring / f32::max(ring_solid, 1e-9);
        let limit = bright(&base) * 2.0;
        let (mut power, mut toward, mut core) = (Vec3::ZERO, Vec3::ZERO, 0.0);
        let mut covered = Vec::new();
        for (index, _, solid) in self.cone(middle, SUN_CONE) {
            let color = self.pixels[index];
            if bright(&color) > limit {
                let extra = (color - base).max(Vec3::ZERO) * solid;
                power += extra;
                toward += place(index) * extra.dot(LUMINANCE);
                covered.push(index);
            }
            if bright(&color) > half {
                core += solid;
            }
        }
        let area = TAU / width as f32 * PI / height as f32;
        let mut sky = 0.0;
        for (y, row) in self.pixels.chunks(width).enumerate() {
            let rise = (0.5 - (y as f32 + 0.5) / height as f32) * PI;
            sky += row.iter().map(bright).sum::<f32>() * area * rise.cos();
        }
        let rest = (sky - power.dot(LUMINANCE)) * 0.25;
        if power.dot(LUMINANCE) < SUN_SHARE * rest || covered.is_empty() {
            return None;
        }
        for index in covered {
            self.pixels[index] = base;
        }
        Some(BackdropSun {
            direction: toward.normalize_or(middle),
            irradiance: power,
            angle: (2.0 * (core / PI).sqrt()).clamp(0.009, 0.1),
        })
    }

    fn fold(&self, side: usize) -> Vec<Vec3> {
        let step = 1.0 / side as f32;
        let mut level = Vec::with_capacity(side * side);
        for y in 0..side {
            for x in 0..side {
                let sum: Vec3 = [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)]
                    .into_iter()
                    .map(|(right, down)| {
                        self.sample(Backdrop::direction(
                            vec2(x as f32 + right, y as f32 + down) * step,
                        ))
                    })
                    .sum();
                level.push(sum * 0.25);
            }
        }
        level
    }
}

fn halve(level: &[Vec3], side: usize) -> Vec<Vec3> {
    let half = side / 2;
    (0..half * half)
        .map(|index| {
            let first = (index / half) * 2 * side + (index % half) * 2;
            (level[first] + level[first + 1] + level[first + side] + level[first + side + 1]) * 0.25
        })
        .collect()
}

fn pack(color: Vec3) -> u32 {
    const LARGEST: f32 = 65_408.0;
    let color = color.clamp(Vec3::ZERO, Vec3::splat(LARGEST));
    let most = color.max_element();
    if most < 1e-7 {
        return 0;
    }
    let mut exponent = (most.log2().floor() as i32).max(-16) + 16;
    let mut scale = 2f32.powi(exponent - 24);
    if (most / scale).round() >= 512.0 {
        exponent += 1;
        scale *= 2.0;
    }
    let [red, green, blue] = (color / scale).round().to_array().map(|part| part as u32);
    (exponent as u32) << 27 | blue << 18 | green << 9 | red
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shone(sun: Option<Vec3>) -> Panorama {
        let size = [512, 256];
        let mut panorama = Panorama {
            size,
            pixels: vec![Vec3::ZERO; size[0] * size[1]],
        };
        for index in 0..panorama.pixels.len() {
            let direction =
                panorama.direction((index % size[0]) as f32 + 0.5, (index / size[0]) as f32 + 0.5);
            let near = sun.is_some_and(|sun| sun.dot(direction) > 0.9996);
            panorama.pixels[index] = vec3(0.3, 0.5, 1.0) * (1.0 + direction.y)
                + if near { Vec3::splat(4000.0) } else { Vec3::ZERO };
        }
        panorama
    }

    #[test]
    fn packed_colors_keep_their_value() {
        for color in [
            vec3(0.01, 0.5, 1.0),
            vec3(900.0, 3.0, 0.0),
            vec3(1e-4, 2e-4, 3e-4),
            Vec3::splat(511.9),
        ] {
            let apart = (Backdrop::color(pack(color)) - color).abs().max_element();
            assert!(apart <= color.max_element() / 500.0, "{color} {apart}");
        }
        assert_eq!(pack(Vec3::ZERO), 0);
    }

    #[test]
    fn the_sun_leaves_the_picture_and_becomes_a_light() {
        let place = vec3(0.4, 0.6, -0.5).normalize();
        let mut panorama = shone(Some(place));
        let sun = panorama.take_sun().unwrap();
        assert!(sun.direction.dot(place) > 0.9999, "{:?}", sun.direction);
        let expected = 4000.0 * TAU * (1.0 - 0.9996);
        assert!(
            (sun.irradiance.y / expected - 1.0).abs() < 0.1,
            "{}",
            sun.irradiance.y
        );
        assert!(panorama.pixels.iter().all(|pixel| pixel.max_element() < 5.0));
    }

    #[test]
    fn an_even_sky_has_no_sun() {
        assert_eq!(shone(None).take_sun(), None);
    }

    #[test]
    fn every_direction_finds_its_color() {
        let panorama = shone(None);
        let side = 256;
        let level = panorama.fold(side);
        for index in (0..level.len()).step_by(977) {
            let place = vec2((index % side) as f32 + 0.5, (index / side) as f32 + 0.5) / side as f32;
            let expected = vec3(0.3, 0.5, 1.0) * (1.0 + Backdrop::direction(place).y);
            assert!((level[index] - expected).abs().max_element() < 0.02);
        }
        let backdrop = Backdrop::from_panorama([512, 256], panorama.pixels).unwrap();
        assert_eq!((backdrop.side, backdrop.mips), (256, 7));
        let texels: usize = (0..7).map(|mip| (256usize >> mip).pow(2)).sum();
        assert_eq!(backdrop.texels.len(), texels);
    }
}
