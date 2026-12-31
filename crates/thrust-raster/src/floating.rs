use crate::backend::{Backend, BufferKind, BufferUse};
use crate::flight::{Speck, flight};
use thrust_core::Result;
use thrust_core::bytemuck::cast_slice;
use thrust_core::math::{Affine3A, Quat, Vec3};
use thrust_scene::{Burst, Glows, ParticleExtras, ParticleKind};

const SAMPLES: usize = 4096;
const SAMPLES_OF_A_BURST: u32 = 4;
const SIZE_SHARE: [f32; 2] = [0.35, 0.3];

pub(crate) struct Pool<B: Backend> {
    buffer: Option<B::Buffer>,
    capacity: usize,
    next: usize,
    pub used: usize,
    pub fresh: Vec<Speck>,
}

#[derive(Clone, Copy)]
struct Sample {
    speck: Speck,
    slot: usize,
    weight: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Fire {
    pub place: Vec3,
    pub radius: f32,
    pub color: Vec3,
}

pub(crate) struct Floating {
    glows: Glows,
    samples: Vec<Sample>,
    next_sample: usize,
    sums: Vec<(Vec3, f32, Vec3)>,
    models: Vec<Option<Speck>>,
    next_model: usize,
}

pub(crate) struct Moment<'a> {
    pub kinds: &'a [ParticleKind],
    pub wind: Vec3,
    pub clock: f32,
    pub moved: &'a [[f32; 4]],
}

fn size_of_speck(speck: &Speck, kind: &ParticleKind, share: f32) -> f32 {
    let size = kind.size[0] + (kind.size[1] - kind.size[0]) * share;
    size * (SIZE_SHARE[0] + SIZE_SHARE[1] * speck.seed)
}

fn strength(kind: &ParticleKind, share: f32) -> f32 {
    ((1.0 - share) / kind.fade.clamp(0.001, 1.0)).clamp(0.0, 1.0)
}

pub(crate) fn largest(kind: &ParticleKind, seed: f32) -> f32 {
    let size = kind.size[0].max(kind.size[1]);
    size * (SIZE_SHARE[0] + SIZE_SHARE[1] * seed) * 2.0
}

impl<B: Backend> Pool<B> {
    pub fn new(device: &B, capacity: usize) -> Result<Self> {
        let size = capacity * size_of::<Speck>();
        let buffer = (size > 0).then(|| device.buffer(BufferKind::Vertices, size, BufferUse::Patched));
        Ok(Self {
            buffer: buffer.transpose()?,
            capacity,
            next: 0,
            used: 0,
            fresh: Vec::with_capacity(capacity),
        })
    }

    pub fn add(&mut self, speck: Speck) {
        if self.fresh.len() < self.capacity {
            self.fresh.push(speck);
        }
    }

    pub fn room(&self) -> usize {
        self.capacity - self.fresh.len()
    }

    pub fn is_real(&self) -> bool {
        self.buffer.is_some()
    }

    pub fn forget(&mut self) {
        (self.next, self.used) = (0, 0);
    }

    pub fn flush(&mut self, device: &B) -> Result<()> {
        let Some(buffer) = &self.buffer else {
            return Ok(());
        };
        let count = self.fresh.len();
        let (end, rest) = self.fresh.split_at(count.min(self.capacity - self.next));
        let start = self.next * size_of::<Speck>();
        let mut written = Ok(());
        if !end.is_empty() {
            written = device.write_buffer(buffer, start, cast_slice(end));
        }
        if !rest.is_empty() {
            written = written.and(device.write_buffer(buffer, 0, cast_slice(rest)));
        }
        self.used = self.used.max((self.next + count).min(self.capacity));
        self.next = (self.next + count) % self.capacity;
        self.fresh.clear();
        written
    }

    pub fn shown(&self) -> Option<(&B::Buffer, u32)> {
        let buffer = self.buffer.as_ref().filter(|_| self.used > 0)?;
        Some((buffer, self.used as u32))
    }

    pub fn buffer(self) -> Option<B::Buffer> {
        self.buffer
    }

    pub fn bytes(&self) -> usize {
        self.buffer.as_ref().map_or(0, B::buffer_bytes)
    }
}

impl Floating {
    pub fn new(extras: &ParticleExtras) -> Self {
        let samples = if extras.lamps > 0 { SAMPLES } else { 0 };
        Self {
            glows: Glows::new(extras.lamps),
            samples: Vec::with_capacity(samples),
            next_sample: 0,
            sums: vec![(Vec3::ZERO, 0.0, Vec3::ZERO); extras.lamps],
            models: vec![None; extras.models],
            next_model: 0,
        }
    }

    pub fn shift(&mut self, way: Vec3) {
        self.glows.shift(way);
    }

    pub fn forget(&mut self) {
        self.samples.clear();
        self.next_sample = 0;
        self.models.fill(None);
        self.next_model = 0;
    }

    pub fn join(&mut self, kind: &ParticleKind, burst: &Burst, clock: f32) -> Option<usize> {
        self.glows.join(kind, burst, f64::from(clock))
    }

    pub fn light(&mut self, slot: usize, number: u32, count: u32, speck: &Speck) {
        let taken = count.min(SAMPLES_OF_A_BURST);
        if number >= taken {
            return;
        }
        let sample = Sample {
            speck: *speck,
            slot,
            weight: count as f32 / taken as f32,
        };
        if self.samples.len() < SAMPLES {
            self.samples.push(sample);
        } else {
            self.samples[self.next_sample] = sample;
        }
        self.next_sample = (self.next_sample + 1) % SAMPLES;
    }

    pub fn take(&mut self, speck: Speck) {
        if self.models.is_empty() {
            return;
        }
        self.models[self.next_model] = Some(speck);
        self.next_model = (self.next_model + 1) % self.models.len();
    }

    pub fn pass(&mut self, moment: &Moment, delta: f32) {
        self.glows.pass(delta, f64::from(moment.clock));
        self.sums.fill((Vec3::ZERO, 0.0, Vec3::ZERO));
        for sample in &self.samples {
            let kind = &moment.kinds[sample.speck.kind as usize];
            let age = moment.clock - sample.speck.birth;
            if age < 0.0 || age >= sample.speck.life {
                continue;
            }
            let back = Vec3::from_slice(&moment.moved[sample.speck.origin as usize]);
            let now = flight(&sample.speck, kind, moment.wind, back, age);
            if now.gone {
                continue;
            }
            let share = age / sample.speck.life;
            let radius = size_of_speck(&sample.speck, kind, share);
            let swept = now.speed.length() * kind.stretch;
            let area = radius * (radius + swept * std::f32::consts::FRAC_2_PI) / 3.0;
            let tint = kind.color[0].lerp(kind.color[1], share);
            let light = tint * (kind.glow * strength(kind, share) * area * sample.weight);
            let weight = light.max_element();
            let sum = &mut self.sums[sample.slot];
            sum.0 += now.place * weight;
            sum.1 += weight;
            sum.2 += light;
        }
    }

    pub fn fires(&self) -> impl Iterator<Item = Fire> {
        let slots = self.glows.slots().iter().zip(&self.sums);
        slots.map(|(glow, (place, weight, color))| match glow {
            Some(glow) if *weight > 0.0 => Fire {
                place: *place / *weight,
                radius: glow.radius,
                color: *color,
            },
            _ => Fire::default(),
        })
    }

    pub fn model_count(&self) -> usize {
        self.models.len()
    }

    pub fn model(&mut self, slot: usize, moment: &Moment) -> Option<(usize, Affine3A)> {
        let speck = self.models[slot]?;
        let kind = &moment.kinds[speck.kind as usize];
        let age = moment.clock - speck.birth;
        let back = Vec3::from_slice(&moment.moved[speck.origin as usize]);
        let now = flight(&speck, kind, moment.wind, back, age);
        if age >= speck.life || now.gone || kind.model.is_none() {
            self.models[slot] = None;
            return None;
        }
        let share = (age / speck.life).max(0.0);
        let size = (size_of_speck(&speck, kind, share) * 2.0 * strength(kind, share)).max(1e-4);
        let height = (speck.seed * 91.7).fract() * 2.0 - 1.0;
        let around = (speck.seed * 37.3).fract() * std::f32::consts::TAU;
        let flat = (1.0 - height * height).max(0.0).sqrt();
        let axis = Vec3::new(flat * around.cos(), height, flat * around.sin()).normalize_or(Vec3::Y);
        let angle = speck.seed * 40.0 + now.moving * kind.spin * (speck.seed + 0.5);
        let turn = Quat::from_axis_angle(axis, angle);
        let matrix = Affine3A::from_scale_rotation_translation(Vec3::splat(size), turn, now.place);
        Some(((kind.model?).0, matrix))
    }
}
