use crate::backend::{Backend, Filter, Pixels, TextureLayout};
use std::f32::consts::PI;
use thrust_core::math::{Vec2, Vec3};
use thrust_core::{Result, bytemuck};
use thrust_scene::{Environment, Sky};

const SIDE: usize = 64;
const LEVELS: u32 = 7;
const ROWS_PER_FRAME: usize = 2;
const EARTH: f32 = 6_360_000.0;
const ATMOSPHERE: f32 = 6_420_000.0;
const RAYLEIGH: Vec3 = Vec3::new(5.802e-6, 13.558e-6, 33.1e-6);
const OZONE: Vec3 = Vec3::new(0.65e-6, 1.881e-6, 0.085e-6);
const MIE: f32 = 5.0e-6;
const HEIGHTS: usize = 24;
const ANGLES: usize = 64;
const STEPS: usize = 20;
const SUNLIGHT: f32 = 28.0;
const NIGHT_GLOW: Vec3 = Vec3::new(0.0016, 0.0028, 0.0062);

type Texel = [f32; 3];

#[derive(Clone, Copy)]
pub(crate) struct Indoors {
    pub open: f32,
    pub level: f32,
}

pub(crate) struct SkyLight<B: Backend> {
    textures: Vec<B::Texture>,
    current: usize,
    depths: Vec<Vec3>,
    working: Vec<Texel>,
    shrunk: Vec<Texel>,
    row: usize,
    wanted: Mood,
    shown: Option<Mood>,
    pub ambient: [Vec3; 4],
    average: f32,
    exposure: Option<f32>,
}

#[derive(Clone, Copy, PartialEq)]
struct Mood {
    sun: Vec3,
    grey: f32,
}

fn smooth(from: f32, to: f32, value: f32) -> f32 {
    let t = ((value - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn exponent(value: Vec3) -> Vec3 {
    (-value).exp()
}

pub(crate) fn luminance(color: Vec3) -> f32 {
    color.dot(Vec3::new(0.2126, 0.7152, 0.0722))
}

fn densities(height: f32) -> Vec3 {
    let ozone = (1.0 - (height - 25_000.0).abs() / 15_000.0).max(0.0);
    Vec3::new((-height / 8000.0).exp(), (-height / 1200.0).exp(), ozone)
}

fn leaving(origin: Vec3, direction: Vec3) -> f32 {
    let along = origin.dot(direction);
    (along * along - origin.length_squared() + ATMOSPHERE * ATMOSPHERE)
        .max(0.0)
        .sqrt()
        - along
}

fn extinction(depth: Vec3) -> Vec3 {
    exponent(RAYLEIGH * depth.x + Vec3::splat(MIE * 1.1 * depth.y) + OZONE * depth.z)
}

fn level_height(level: usize) -> f32 {
    let part = level as f32 / (HEIGHTS - 1) as f32;
    part * part * (ATMOSPHERE - EARTH)
}

fn light_depth(height: f32, cosine: f32) -> Vec3 {
    let origin = Vec3::Y * (EARTH + height);
    let direction = Vec3::new((1.0 - cosine * cosine).max(0.0).sqrt(), cosine, 0.0);
    let along = origin.dot(direction);
    if along < 0.0 && along * along - origin.length_squared() + EARTH * EARTH > 0.0 {
        return Vec3::splat(1e9);
    }
    let stride = leaving(origin, direction) / 12.0;
    let steps = (0..12).map(|step| (origin + direction * (stride * (step as f32 + 0.5))).length() - EARTH);
    steps.map(densities).sum::<Vec3>() * stride
}

fn decode(x: usize, y: usize) -> Vec3 {
    let e = (Vec2::new(x as f32, y as f32) + 0.5) / SIDE as f32 * 2.0 - 1.0;
    let p = Vec2::new(e.x + e.y, e.x - e.y) * 0.5;
    Vec3::new(p.x, 1.0 - p.x.abs() - p.y.abs(), p.y).normalize()
}

impl<B: Backend> SkyLight<B> {
    pub fn new(device: &B) -> Result<Self> {
        let texture = || {
            device.texture(TextureLayout {
                levels: LEVELS,
                ..TextureLayout::plain(Pixels::Sky, [SIDE as u32; 2], Filter::Smooth, None)
            })
        };
        let depths = (0..HEIGHTS * ANGLES).map(|index| {
            let cosine = (index % ANGLES) as f32 / (ANGLES - 1) as f32 * 2.0 - 1.0;
            light_depth(level_height(index / ANGLES), cosine * cosine.abs())
        });
        Ok(Self {
            textures: vec![texture()?, texture()?],
            current: 0,
            depths: depths.collect(),
            working: vec![[0.0; 3]; SIDE * SIDE],
            shrunk: vec![[0.0; 3]; SIDE * SIDE / 4],
            row: 0,
            wanted: Mood {
                sun: Vec3::Y,
                grey: 0.0,
            },
            shown: None,
            ambient: [Vec3::ZERO; 4],
            average: 0.1,
            exposure: None,
        })
    }

    pub fn texture(&self) -> &B::Texture {
        &self.textures[self.current]
    }

    pub fn bytes(&self) -> usize {
        self.textures.iter().map(B::texture_bytes).sum()
    }

    fn toward_light(&self, height: f32, cosine: f32) -> Vec3 {
        let level = ((height.max(0.0) / (ATMOSPHERE - EARTH)).sqrt() * (HEIGHTS - 1) as f32)
            .min((HEIGHTS - 1) as f32 - 1e-3);
        let bent = cosine.signum() * cosine.abs().sqrt();
        let angle = ((bent * 0.5 + 0.5) * (ANGLES - 1) as f32).clamp(0.0, (ANGLES - 1) as f32 - 1e-3);
        let (row, column) = (level as usize, angle as usize);
        let across = |row: usize| {
            let start = row * ANGLES + column;
            self.depths[start].lerp(self.depths[start + 1], angle.fract())
        };
        extinction(across(row).lerp(across(row + 1), level.fract()))
    }

    fn radiance(&self, direction: Vec3, mood: &Mood) -> Vec3 {
        let origin = Vec3::Y * (EARTH + 50.0);
        let end = leaving(origin, direction);
        let mu = direction.dot(mood.sun);
        let g = 0.78f32;
        let rayleigh_phase = 3.0 / (16.0 * PI) * (1.0 + mu * mu);
        let mie_phase = 3.0 / (8.0 * PI) * ((1.0 - g * g) * (1.0 + mu * mu))
            / ((2.0 + g * g) * (1.0 + g * g - 2.0 * g * mu).powf(1.5));
        let glow = smooth(-0.12, 0.3, mood.sun.y);
        let (mut depth, mut rayleigh, mut mie, mut multiple) =
            (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, Vec3::ZERO);
        let mut previous = 0.0;
        for step in 0..STEPS {
            let next = end * ((step + 1) as f32 / STEPS as f32).powi(2);
            let stride = next - previous;
            let place = origin + direction * (previous + stride * 0.5);
            previous = next;
            let away = place.length();
            let density = densities(away - EARTH) * stride;
            depth += density;
            let to_eye = extinction(depth);
            let to_light = self.toward_light(away - EARTH, place.dot(mood.sun) / away);
            rayleigh += to_eye * to_light * density.x;
            mie += to_eye * to_light * density.y;
            multiple += (RAYLEIGH * density.x + Vec3::splat(MIE * density.y)) * to_eye * glow;
        }
        let single = rayleigh * RAYLEIGH * rayleigh_phase + mie * MIE * mie_phase;
        let clear = (single + multiple * 0.022) * SUNLIGHT + NIGHT_GLOW;
        let dull = Vec3::splat(luminance(clear)) * (0.55 + 0.25 * direction.y);
        clear.lerp(dull, mood.grey)
    }

    pub fn forget(&mut self) {
        self.shown = None;
    }

    pub fn borrow(&mut self, ambient: [Vec3; 4], average: f32) {
        (self.ambient, self.average) = (ambient, average);
    }

    pub fn update(&mut self, device: &B, environment: &Environment, sky: &Sky, reset: bool) -> Result<()> {
        let grey = environment
            .rain
            .max(environment.snowfall * 0.8)
            .max(environment.cloud_cover * environment.cloud_cover * 0.8);
        let mood = Mood { sun: sky.sun, grey };
        let whole = reset || self.shown.is_none();
        if whole {
            self.wanted = mood;
            self.row = 0;
        }
        if whole || self.row > 0 || self.shown != Some(mood) {
            if self.row == 0 {
                self.wanted = mood;
            }
            let count = if whole { SIDE } else { ROWS_PER_FRAME };
            let wanted = self.wanted;
            for y in self.row..(self.row + count).min(SIDE) {
                for x in 0..SIDE {
                    self.working[y * SIDE + x] = self.radiance(decode(x, y), &wanted).to_array();
                }
            }
            self.row += count;
            if self.row >= SIDE {
                self.row = 0;
                self.shown = Some(self.wanted);
                self.publish(device)?;
            }
        }
        Ok(())
    }

    pub fn expose(
        &mut self,
        environment: &Environment,
        sky: &Sky,
        indoors: Indoors,
        reset: bool,
        delta: f32,
    ) -> f32 {
        let ground = 0.12 * (luminance(sky.light_color) * sky.light.y.max(0.0) + luminance(self.ambient[0]));
        let average = (self.average.max(1e-5).log2() * 0.4 + ground.max(1e-5).log2() * 0.6).exp2();
        let average = average.powf(indoors.open) * indoors.level.max(1e-3).powf(1.0 - indoors.open);
        let target =
            0.4 * (1.0 + (0.7 + 0.8 * environment.rain) * sky.night * indoors.open) * average.powf(-0.72);
        let target = target.clamp(0.12, 20.0);
        let current = self.exposure.filter(|_| !reset).unwrap_or(target);
        let exposure = current + (target - current) * (1.0 - (-delta * 2.5).exp());
        self.exposure = Some(exposure);
        exposure
    }

    fn publish(&mut self, device: &B) -> Result<()> {
        let (mut total, mut slope, mut area) = (Vec3::ZERO, [Vec3::ZERO; 3], 0.0);
        for y in 0..SIDE {
            for x in 0..SIDE {
                let direction = decode(x, y);
                let flat = direction.x.abs() + direction.y + direction.z.abs();
                let weight = flat * flat * flat;
                let color = Vec3::from(self.working[y * SIDE + x]) * weight;
                total += color;
                for (axis, sum) in slope.iter_mut().enumerate() {
                    *sum += color * direction[axis];
                }
                area += weight;
            }
        }
        self.average = luminance(total / area);
        let scale = 0.5 / area;
        let below = total / area * Vec3::new(0.30, 0.28, 0.24);
        self.ambient = [
            total * scale + below * 0.5,
            slope[0] * scale * 2.0,
            slope[1] * scale * 2.0 - below * 0.5,
            slope[2] * scale * 2.0,
        ];
        self.current = (self.current + 1) % self.textures.len();
        device.write_texture(
            &self.textures[self.current],
            0,
            [0, 0, SIDE, SIDE],
            bytemuck::cast_slice(&self.working),
        )?;
        let mut side = SIDE / 2;
        for level in 1..LEVELS {
            for y in 0..side {
                for x in 0..side {
                    let source = if level == 1 { &self.working } else { &self.shrunk };
                    let at = |dx: usize, dy: usize| Vec3::from(source[(y * 2 + dy) * side * 2 + x * 2 + dx]);
                    let mean = (at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) * 0.25;
                    self.shrunk[y * side + x] = mean.to_array();
                }
            }
            let bytes = bytemuck::cast_slice(&self.shrunk[..side * side]);
            device.write_texture(&self.textures[self.current], level, [0, 0, side, side], bytes)?;
            side /= 2;
        }
        Ok(())
    }
}
