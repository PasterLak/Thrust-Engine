use crate::backend::{Backend, BufferKind, BufferUse};
use crate::flight::{GRAVITY, NEVER, Speck, landing, resistance};
use crate::floating::{Fire, Floating, Moment, Pool, largest};
use crate::scene::COPIES;
use thrust_core::bytemuck::{Pod, Zeroable, bytes_of};
use thrust_core::math::{Affine3A, Vec3, Vec4};
use thrust_core::{Error, Random, Result};
use thrust_scene::{Burst, Impact, ParticleExtras, ParticleKind, ParticleRoom, ParticleShape};

pub const KINDS: usize = 32;
const MOST_PARTICLES: usize = 1 << 17;
const MOST_BURSTS: usize = 256;
const MOST_LAMPS: usize = 64;
const MOST_MODELS: usize = 1 << 16;
const BODY: f32 = 0.6;
const NO_FLOOR: f32 = -1e6;
const TIRED: f32 = 2048.0;
const LONGEST: f32 = 8192.0;

const ORIGINS: usize = 8;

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
    pub body: &'a dyn Fn(usize) -> f32,
}

pub(crate) struct Particles<B: Backend> {
    kinds: Vec<ParticleKind>,
    queued: Vec<Burst>,
    specks: Pool<B>,
    trails: Pool<B>,
    floating: Floating,
    casts: bool,
    shading: f32,
    wind: Vec3,
    clock: f32,
    awake: f32,
    random: Random,
    origin: usize,
    moved: [[f32; 4]; ORIGINS],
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
    let shape = match kind.shape {
        ParticleShape::Puff => ParticleShape::Soft,
        shape => shape,
    } as u32 as f32;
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
        air: [
            resistance(kind),
            kind.wind.max(0.0) / resistance(kind),
            kind.trail.max(0.0),
            0.0,
        ],
    }
}

impl<B: Backend> Particles<B> {
    pub fn new(device: &B, room: &ParticleRoom, extras: &ParticleExtras) -> Result<Self> {
        if room.kinds.len() > KINDS {
            return Err(limit(format!("more than {KINDS} kinds of particles")));
        }
        if room.capacity > MOST_PARTICLES {
            return Err(limit(format!("more than {MOST_PARTICLES} particles")));
        }
        if extras.lamps > MOST_LAMPS {
            return Err(limit(format!("more than {MOST_LAMPS} lamps of particles")));
        }
        if extras.models > MOST_MODELS || extras.trails > MOST_PARTICLES {
            return Err(limit("more models or trails of particles".into()));
        }
        let nothing = ParticleExtras::default();
        let extras = if room.capacity > 0 { extras } else { &nothing };
        let copies = if room.capacity > 0 { COPIES } else { 0 };
        let uniforms = (0..copies)
            .map(|_| device.buffer(BufferKind::Uniforms, size_of::<KindData>(), BufferUse::PerFrame));
        let bursts = if room.capacity > 0 { MOST_BURSTS } else { 0 };
        Ok(Self {
            kinds: room.kinds.clone(),
            queued: Vec::with_capacity(bursts),
            specks: Pool::new(device, room.capacity)?,
            trails: Pool::new(device, extras.trails)?,
            floating: Floating::new(extras),
            casts: extras.traced,
            shading: 0.0,
            wind: Vec3::ZERO,
            clock: 0.0,
            awake: 0.0,
            random: Random::new(7),
            origin: 0,
            moved: [[0.0; 4]; ORIGINS],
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
        self.floating.shift(way);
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
        if burst.count == 0 || !self.specks.is_real() {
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
        let lit = kind.opacity > 0.0 && kind.model.is_none();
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
        let body = kind.model.map_or(0.0, |mesh| (around.body)(mesh.0) * BODY);
        let lamp = self.floating.join(&kind, burst, self.clock);
        let (pull, drag) = (kind.gravity * GRAVITY, resistance(&kind));
        let count = match kind.model {
            Some(_) => burst.count as usize,
            None => (burst.count as usize).min(self.specks.room()),
        };
        for number in 0..count {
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
            let seed = unit();
            let floor = floor + body * largest(&kind, seed);
            let landing = if falls && floor > NO_FLOOR {
                landing(position.y, velocity.y - wind, pull, drag, floor, life)
            } else {
                NEVER
            };
            let speck = Speck {
                position,
                birth: self.clock,
                velocity,
                life,
                light,
                floor,
                kind: burst.kind as f32,
                seed,
                landing,
                origin: self.origin as f32,
            };
            if kind.model.is_some() {
                self.floating.take(speck);
                continue;
            }
            self.specks.add(speck);
            if kind.trail > 0.0 {
                self.trails.add(speck);
            }
            if let Some(lamp) = lamp {
                self.floating.light(lamp, number as u32, burst.count, &speck);
            }
        }
        let until = self.clock + burst.life[0].max(burst.life[1]) + 0.1;
        self.awake = self.awake.max(until);
        if lit {
            self.shading = self.shading.max(until);
        }
    }

    pub fn advance(&mut self, device: &B, copy: usize, mut around: Around) -> Result<()> {
        if !self.specks.is_real() {
            return Ok(());
        }
        self.wind = around.wind;
        self.clock += around.delta.max(0.0);
        if self.clock > self.awake || self.clock > LONGEST {
            self.specks.forget();
            self.trails.forget();
            self.floating.forget();
            if self.clock > TIRED {
                (self.clock, self.awake, self.shading) = (0.0, 0.0, 0.0);
            }
        }
        for index in 0..self.queued.len() {
            let burst = self.queued[index];
            self.born(&burst, &mut around);
        }
        self.queued.clear();
        self.specks.flush(device)?;
        self.trails.flush(device)?;
        let moment = Moment {
            kinds: &self.kinds,
            wind: self.wind,
            clock: self.clock,
            moved: &self.moved,
        };
        self.floating.pass(&moment, around.delta);
        if self.specks.used > 0 {
            let data = self.data(around.wind);
            device.write_buffer(&self.uniforms[copy], 0, bytes_of(&data))?;
        }
        Ok(())
    }

    pub fn shown(&self, copy: usize) -> Option<(&B::Buffer, &B::Buffer, u32)> {
        let (specks, count) = self.specks.shown()?;
        Some((specks, self.uniforms.get(copy)?, count))
    }

    pub fn trails(&self, copy: usize) -> Option<(&B::Buffer, &B::Buffer, u32)> {
        let (specks, count) = self.trails.shown()?;
        Some((specks, self.uniforms.get(copy)?, count))
    }

    pub fn is_seen_around(&self) -> bool {
        self.casts
    }

    pub fn casts(&self) -> bool {
        self.casts && self.shading >= self.clock
    }

    pub fn fires(&self) -> impl Iterator<Item = Fire> {
        self.floating.fires()
    }

    pub fn model_count(&self) -> usize {
        self.floating.model_count()
    }

    pub fn model(&mut self, slot: usize) -> Option<(usize, Affine3A)> {
        let moment = Moment {
            kinds: &self.kinds,
            wind: self.wind,
            clock: self.clock,
            moved: &self.moved,
        };
        self.floating.model(slot, &moment)
    }

    pub fn bytes(&self) -> usize {
        let uniforms = self.uniforms.iter().map(B::buffer_bytes).sum::<usize>();
        uniforms + self.specks.bytes() + self.trails.bytes()
    }

    pub fn delete(self, device: &B) {
        let pools = [self.specks, self.trails].into_iter().filter_map(Pool::buffer);
        for buffer in pools.chain(self.uniforms) {
            device.delete_buffer(buffer);
        }
    }
}
