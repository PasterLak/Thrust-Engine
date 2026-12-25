use crate::backend::{Backend, BufferKind, BufferUse};
use crate::scene::COPIES;
use thrust_core::bytemuck::{Pod, Zeroable, bytes_of, cast_slice};
use thrust_core::math::{Vec3, Vec4};
use thrust_core::{Error, Random, Result};
use thrust_scene::{Burst, Impact, ParticleKind, ParticleRoom};

pub const KINDS: usize = 32;
const MOST_PARTICLES: usize = 1 << 17;
const MOST_BURSTS: usize = 256;
const GRAVITY: f32 = 9.81;
const NO_FLOOR: f32 = -1e6;
const NEVER: f32 = 1e6;
const LEAST_DRAG: f32 = 0.02;
const SEARCH: usize = 24;
const TIRED: f32 = 2048.0;
const LONGEST: f32 = 8192.0;

const ORIGINS: usize = 8;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct Speck {
    pub position: Vec3,
    pub birth: f32,
    pub velocity: Vec3,
    pub life: f32,
    pub light: Vec3,
    pub floor: f32,
    pub kind: f32,
    pub seed: f32,
    pub landing: f32,
    pub origin: f32,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct KindRecord {
    color: [f32; 4],
    last_color: [f32; 4],
    motion: [f32; 4],
    shape: [f32; 4],
    air: [f32; 4],
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct KindData {
    kinds: [KindRecord; KINDS],
    clock: [f32; 4],
    moved: [[f32; 4]; ORIGINS],
}

pub(crate) struct Around<'a> {
    pub wind: Vec3,
    pub delta: f32,
    pub light: &'a mut dyn FnMut(Vec3) -> Vec3,
    pub floor: &'a mut dyn FnMut(Vec3) -> f32,
}

pub(crate) struct Particles<B: Backend> {
    kinds: Vec<ParticleKind>,
    queued: Vec<Burst>,
    fresh: Vec<Speck>,
    capacity: usize,
    next: usize,
    used: usize,
    clock: f32,
    awake: f32,
    random: Random,
    origin: usize,
    moved: [[f32; 4]; ORIGINS],
    specks: Option<B::Buffer>,
    uniforms: Vec<B::Buffer>,
}

fn limit(text: String) -> Error {
    Error::new("raster.limit", text)
}

fn record(kind: &ParticleKind) -> KindRecord {
    let impact = match kind.impact {
        Impact::Pass => -2.0,
        Impact::Vanish => -1.0,
        Impact::Stick => 0.0,
        Impact::Bounce(share) => share.clamp(0.01, 1.0),
    };
    let shape = kind.shape as u32 as f32;
    KindRecord {
        color: kind.color[0].extend(kind.size[0]).to_array(),
        last_color: kind.color[1].extend(kind.size[1]).to_array(),
        motion: [
            kind.glow,
            kind.opacity.clamp(0.0, 1.0),
            kind.gravity * GRAVITY,
            impact,
        ],
        shape: [kind.stretch, kind.spin, kind.fade.clamp(0.001, 1.0), shape],
        air: [resistance(kind), kind.wind.max(0.0) / resistance(kind), 0.0, 0.0],
    }
}

fn resistance(kind: &ParticleKind) -> f32 {
    (kind.drag.max(0.0) + kind.wind.max(0.0)).max(LEAST_DRAG)
}

fn height(start: f32, speed: f32, pull: f32, drag: f32, time: f32) -> f32 {
    let last = -pull / drag;
    start + last * time + (speed - last) * (1.0 - (-drag * time).exp()) / drag
}

fn landing(start: f32, speed: f32, pull: f32, drag: f32, floor: f32, life: f32) -> f32 {
    let stride = life / SEARCH as f32;
    let above = |time: f32| height(start, speed, pull, drag, time) > floor;
    let Some(step) = (1..=SEARCH).find(|step| !above(*step as f32 * stride)) else {
        return NEVER;
    };
    let (mut low, mut high) = ((step - 1) as f32 * stride, step as f32 * stride);
    for _ in 0..12 {
        let middle = (low + high) * 0.5;
        if above(middle) {
            low = middle;
        } else {
            high = middle;
        }
    }
    low
}

impl<B: Backend> Particles<B> {
    pub fn new(device: &B, room: &ParticleRoom) -> Result<Self> {
        if room.kinds.len() > KINDS {
            return Err(limit(format!("more than {KINDS} kinds of particles")));
        }
        if room.capacity > MOST_PARTICLES {
            return Err(limit(format!("more than {MOST_PARTICLES} particles")));
        }
        let size = room.capacity * size_of::<Speck>();
        let specks = (size > 0).then(|| device.buffer(BufferKind::Vertices, size, BufferUse::Patched));
        let copies = if size > 0 { COPIES } else { 0 };
        let uniforms = (0..copies)
            .map(|_| device.buffer(BufferKind::Uniforms, size_of::<KindData>(), BufferUse::PerFrame));
        let bursts = if size > 0 { MOST_BURSTS } else { 0 };
        Ok(Self {
            kinds: room.kinds.clone(),
            queued: Vec::with_capacity(bursts),
            fresh: Vec::with_capacity(room.capacity),
            capacity: room.capacity,
            next: 0,
            used: 0,
            clock: 0.0,
            awake: 0.0,
            random: Random::new(7),
            origin: 0,
            moved: [[0.0; 4]; ORIGINS],
            specks: specks.transpose()?,
            uniforms: uniforms.collect::<Result<_>>()?,
        })
    }

    pub fn shift(&mut self, way: Vec3) {
        for burst in &mut self.queued {
            burst.position -= way;
        }
        for moved in &mut self.moved {
            *moved = (Vec4::from_array(*moved) + way.extend(0.0)).to_array();
        }
        self.origin = (self.origin + 1) % ORIGINS;
        self.moved[self.origin] = [0.0; 4];
    }

    pub fn set_kind(&mut self, index: usize, kind: &ParticleKind) -> Result<()> {
        let place = self.kinds.get_mut(index);
        *place.ok_or_else(|| Error::new("render.unknown", "unknown kind of particles"))? = *kind;
        Ok(())
    }

    pub fn burst(&mut self, burst: &Burst) -> Result<()> {
        if burst.kind >= self.kinds.len() {
            return Err(Error::new("render.unknown", "unknown kind of particles"));
        }
        if burst.count == 0 || self.capacity == 0 {
            return Ok(());
        }
        if self.queued.len() == MOST_BURSTS {
            return Err(limit(format!(
                "more than {MOST_BURSTS} bursts of particles in a frame"
            )));
        }
        self.queued.push(*burst);
        Ok(())
    }

    fn data(&self, wind: Vec3) -> KindData {
        let mut data = KindData::zeroed();
        for (place, kind) in data.kinds.iter_mut().zip(&self.kinds) {
            *place = record(kind);
        }
        data.moved = self.moved;
        data.clock = wind.extend(self.clock).to_array();
        data
    }

    fn born(&mut self, burst: &Burst, around: &mut Around) {
        let kind = self.kinds[burst.kind];
        let direction = burst.direction.normalize_or(Vec3::Y);
        let side = direction.any_orthonormal_vector();
        let other = direction.cross(side);
        let widest = burst.spread.clamp(0.0, std::f32::consts::PI).cos();
        let lit = kind.opacity > 0.0;
        let light = if lit {
            (around.light)(burst.position)
        } else {
            Vec3::ZERO
        };
        let falls = kind.impact != Impact::Pass;
        let floor = if falls {
            (around.floor)(burst.position)
        } else {
            NO_FLOOR
        };
        let floor = floor.max(NO_FLOOR);
        let share = kind.wind.max(0.0) / resistance(&kind);
        let (pull, drag) = (kind.gravity * GRAVITY, resistance(&kind));
        for _ in 0..(burst.count as usize).min(self.capacity - self.fresh.len()) {
            let mut unit = || self.random.unit();
            let turn = unit() * std::f32::consts::TAU;
            let cosine = 1.0 + (widest - 1.0) * unit();
            let sine = (1.0 - cosine * cosine).max(0.0).sqrt();
            let toward = direction * cosine + (side * turn.cos() + other * turn.sin()) * sine;
            let (rise, angle) = (unit() * 2.0 - 1.0, unit() * std::f32::consts::TAU);
            let flat = (1.0 - rise * rise).max(0.0).sqrt();
            let offset = Vec3::new(flat * angle.cos(), rise, flat * angle.sin());
            let offset = offset * (burst.radius * unit().cbrt());
            let between = |[low, high]: [f32; 2], part: f32| low + (high - low) * part;
            let velocity = toward * between(burst.speed, unit());
            let life = between(burst.life, unit()).max(1e-3);
            let position = burst.position + offset + velocity * (around.delta * unit());
            let wind = around.wind.y * share;
            let landing = if floor > NO_FLOOR {
                landing(position.y, velocity.y - wind, pull, drag, floor, life)
            } else {
                NEVER
            };
            self.fresh.push(Speck {
                position,
                birth: self.clock,
                velocity,
                life,
                light,
                floor,
                kind: burst.kind as f32,
                seed: unit(),
                landing,
                origin: self.origin as f32,
            });
        }
        self.awake = self
            .awake
            .max(self.clock + burst.life[0].max(burst.life[1]) + 0.1);
    }

    pub fn advance(&mut self, device: &B, copy: usize, mut around: Around) -> Result<()> {
        let Some(buffer) = self.specks.take() else {
            return Ok(());
        };
        self.clock += around.delta.max(0.0);
        if self.clock > self.awake || self.clock > LONGEST {
            (self.next, self.used) = (0, 0);
            if self.clock > TIRED {
                (self.clock, self.awake) = (0.0, 0.0);
            }
        }
        self.fresh.clear();
        for index in 0..self.queued.len() {
            let burst = self.queued[index];
            self.born(&burst, &mut around);
        }
        self.queued.clear();
        let (end, rest) = self
            .fresh
            .split_at(self.fresh.len().min(self.capacity - self.next));
        let start = self.next * size_of::<Speck>();
        let mut written = Ok(());
        if !end.is_empty() {
            written = device.write_buffer(&buffer, start, cast_slice(end));
        }
        if !rest.is_empty() {
            written = written.and(device.write_buffer(&buffer, 0, cast_slice(rest)));
        }
        self.used = self.used.max((self.next + self.fresh.len()).min(self.capacity));
        self.next = (self.next + self.fresh.len()) % self.capacity;
        self.specks = Some(buffer);
        written?;
        if self.used > 0 {
            let data = self.data(around.wind);
            device.write_buffer(&self.uniforms[copy], 0, bytes_of(&data))?;
        }
        Ok(())
    }

    pub fn shown(&self, copy: usize) -> Option<(&B::Buffer, &B::Buffer, u32)> {
        let specks = self.specks.as_ref().filter(|_| self.used > 0)?;
        Some((specks, self.uniforms.get(copy)?, self.used as u32))
    }

    pub fn bytes(&self) -> usize {
        let buffers = self.specks.iter().chain(&self.uniforms);
        buffers.map(B::buffer_bytes).sum()
    }

    pub fn delete(self, device: &B) {
        for buffer in self.specks.into_iter().chain(self.uniforms) {
            device.delete_buffer(buffer);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_speck_lands_where_small_steps_take_it() {
        for (speed, drag) in [(3.0, 0.2), (-1.0, 1.6), (0.0, LEAST_DRAG)] {
            let time = landing(2.0, speed, GRAVITY, drag, 0.5, 6.0);
            let (mut y, mut velocity, mut passed) = (2.0f32, speed, 0.0f32);
            while y > 0.5 {
                let delta = 1e-4;
                velocity -= (GRAVITY + drag * velocity) * delta;
                y += velocity * delta;
                passed += delta;
            }
            assert!((time - passed).abs() < 0.01, "{time} {passed}");
        }
        assert_eq!(landing(2.0, 1.0, -0.5, 0.5, 0.0, 3.0), NEVER);
    }
}
