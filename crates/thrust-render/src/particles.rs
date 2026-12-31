use crate::frame::FrameData;
use crate::guides::Shape;
use crate::live::{limit, unknown};
use crate::particle_extras::Extras;
use crate::scene::{Burst, Impact, ParticleKind, ParticleRoom, Visibility};
use crate::turns::COPIES;
use thrust_core::Result;
use thrust_core::bytemuck::{Pod, Zeroable, cast_slice};
use thrust_core::math::Vec3;
use thrust_gpu::{BufferId, BufferKind, Gpu};

const GROUP: u32 = 64;
const PARTICLE_BYTES: u64 = 48;
const NO_SHARE: u32 = u32::MAX;
const NOBODY: u32 = 255;
pub(crate) const MAX_PARTICLES: usize = 1 << 20;
pub(crate) const MAX_KINDS: usize = 64;
pub(crate) const MAX_BURSTS: usize = 256;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct KindRecord {
    color: Vec3,
    size: f32,
    last_color: Vec3,
    last_size: f32,
    glow: f32,
    opacity: f32,
    gravity: f32,
    drag: f32,
    wind: f32,
    impact: f32,
    stretch: f32,
    spin: f32,
    fade: f32,
    shape: u32,
    trail: f32,
    model: u32,
    blas: [u32; 2],
    body: f32,
    padding: u32,
}

#[derive(Clone, Copy, Pod, Zeroable, Debug, PartialEq)]
#[repr(C)]
pub(crate) struct BurstRecord {
    pub(crate) position: Vec3,
    radius: f32,
    direction: Vec3,
    spread: f32,
    speed: [f32; 2],
    life: [f32; 2],
    kind: u32,
    first: u32,
    count: u32,
    capacity: u32,
    first_trail: u32,
    first_model: u32,
    lamp: u32,
    padding: u32,
}

#[derive(Default)]
pub(crate) struct Ring {
    pub(crate) capacity: u32,
    next: u32,
    pub(crate) used: u32,
    clock: f64,
    awake: f64,
}

impl Ring {
    pub(crate) fn new(capacity: u32) -> Self {
        Self {
            capacity,
            ..Self::default()
        }
    }

    pub(crate) fn pass(&mut self, delta: f32) {
        self.clock += f64::from(delta.max(0.0));
        if self.clock > self.awake {
            (self.next, self.used) = (0, 0);
        }
    }

    fn take(&mut self, count: u32, life: f32) -> u32 {
        let first = self.next;
        self.used = self.used.max((first + count).min(self.capacity));
        self.next = (first + count) % self.capacity;
        self.awake = self.awake.max(self.clock + f64::from(life) + 0.1);
        first
    }

    fn share(&mut self, wanted: bool, count: u32, life: f32) -> u32 {
        if !wanted || self.capacity == 0 {
            return NO_SHARE;
        }
        self.take(count.min(self.capacity), life)
    }
}

pub(crate) struct Particles {
    pub(crate) ring: Ring,
    pub(crate) extras: Extras,
    looks: Vec<ParticleKind>,
    reaches: Vec<f32>,
    kinds: Vec<KindRecord>,
    pub(crate) queued: Vec<BurstRecord>,
    spawning: Vec<BurstRecord>,
    pub pool: BufferId,
    kind_buffers: [BufferId; COPIES],
    burst_buffers: [BufferId; COPIES],
}

fn model_of(
    kind: &ParticleKind,
    reaches: &[f32],
    shape: impl Fn(usize) -> Option<Shape>,
) -> Result<Option<(Shape, f32)>> {
    let Some(mesh) = kind.model else {
        return Ok(None);
    };
    let found = shape(mesh.0).zip(reaches.get(mesh.0).copied());
    found.map(Some).ok_or_else(|| unknown("mesh for particles"))
}

impl KindRecord {
    fn new(kind: &ParticleKind, model: Option<(Shape, f32)>) -> Self {
        let ((blas, geometry), body) = model.unwrap_or_default();
        let mask = model.map_or(0, |_| Visibility::Solid.mask() << 24);
        Self {
            color: kind.color[0],
            size: kind.size[0],
            last_color: kind.color[1],
            last_size: kind.size[1],
            glow: kind.glow,
            opacity: kind.opacity.clamp(0.0, 1.0),
            gravity: kind.gravity,
            drag: kind.drag.max(0.0),
            wind: kind.wind.max(0.0),
            impact: match kind.impact {
                Impact::Pass => -2.0,
                Impact::Vanish => -1.0,
                Impact::Stick => 0.0,
                Impact::Bounce(share) => share.clamp(0.01, 1.0),
            },
            stretch: kind.stretch,
            spin: kind.spin,
            fade: kind.fade.clamp(0.001, 1.0),
            shape: kind.shape as u32,
            trail: kind.trail.max(0.0),
            model: geometry | mask,
            blas: [blas as u32, (blas >> 32) as u32],
            body,
            padding: 0,
        }
    }
}

impl Particles {
    pub fn new(
        gpu: &mut Gpu,
        room: &ParticleRoom,
        extras: Extras,
        reaches: Vec<f32>,
        shape: impl Fn(usize) -> Option<Shape>,
    ) -> Result<Self> {
        if room.kinds.len() > MAX_KINDS {
            return Err(limit(&format!("more than {MAX_KINDS} kinds of particles")));
        }
        if room.capacity > MAX_PARTICLES {
            return Err(limit(&format!("more than {MAX_PARTICLES} particles")));
        }
        let capacity = room.capacity as u32;
        let pool = u64::from(capacity.max(1)) * PARTICLE_BYTES;
        let pool = if extras.wanted() {
            gpu.create_buffer_with(&vec![0; pool as usize])?
        } else {
            gpu.create_buffer(pool, BufferKind::Device)?
        };
        let mut records = Vec::with_capacity(room.kinds.len());
        for kind in &room.kinds {
            records.push(KindRecord::new(kind, model_of(kind, &reaches, &shape)?));
        }
        let mut upload =
            |count: usize, size: usize| gpu.create_buffer((count.max(1) * size) as u64, BufferKind::Upload);
        let kinds = room.kinds.len();
        let bursts = if capacity == 0 { 0 } else { MAX_BURSTS };
        Ok(Self {
            kind_buffers: [
                upload(kinds, size_of::<KindRecord>())?,
                upload(kinds, size_of::<KindRecord>())?,
            ],
            burst_buffers: [
                upload(bursts, size_of::<BurstRecord>())?,
                upload(bursts, size_of::<BurstRecord>())?,
            ],
            pool,
            kinds: records,
            looks: room.kinds.clone(),
            reaches,
            extras,
            queued: Vec::with_capacity(bursts),
            spawning: Vec::with_capacity(bursts),
            ring: Ring {
                capacity,
                ..Ring::default()
            },
        })
    }

    pub fn set_kind(
        &mut self,
        index: usize,
        kind: &ParticleKind,
        shape: impl Fn(usize) -> Option<Shape>,
    ) -> Result<()> {
        let model = model_of(kind, &self.reaches, shape)?;
        let record = self
            .kinds
            .get_mut(index)
            .ok_or_else(|| unknown("kind of particles"))?;
        *record = KindRecord::new(kind, model);
        self.looks[index] = *kind;
        Ok(())
    }

    pub fn glowing(&self) -> bool {
        self.kinds.iter().any(|kind| kind.glow > 0.0)
    }

    pub fn burst(&mut self, burst: &Burst) -> Result<()> {
        if burst.kind >= self.kinds.len() {
            return Err(unknown("kind of particles"));
        }
        let count = burst.count.min(self.ring.capacity);
        if count == 0 {
            return Ok(());
        }
        if self.queued.len() == MAX_BURSTS {
            return Err(limit(&format!(
                "more than {MAX_BURSTS} bursts of particles in a frame"
            )));
        }
        let glow = self
            .extras
            .glows
            .join(&self.looks[burst.kind], burst, self.ring.clock);
        self.queued.push(BurstRecord {
            position: burst.position,
            radius: burst.radius,
            direction: burst.direction.normalize_or(Vec3::Y),
            spread: burst.spread.clamp(0.0, std::f32::consts::PI),
            speed: burst.speed,
            life: burst.life,
            kind: burst.kind as u32,
            first: 0,
            count,
            capacity: self.ring.capacity,
            first_trail: 0,
            first_model: 0,
            lamp: glow.map_or(NOBODY, |slot| slot as u32),
            padding: 0,
        });
        Ok(())
    }

    pub fn prepare(&mut self, gpu: &mut Gpu, delta: f32) -> Result<()> {
        self.ring.pass(delta);
        self.spawning.clear();
        std::mem::swap(&mut self.queued, &mut self.spawning);
        for burst in &mut self.spawning {
            let life = burst.life[0].max(burst.life[1]);
            burst.first = self.ring.take(burst.count, life);
            let look = &self.looks[burst.kind as usize];
            let extras = &mut self.extras;
            burst.first_trail = extras.trails.share(look.trail > 0.0, burst.count, life);
            burst.first_model = extras.models.share(look.model.is_some(), burst.count, life);
            if look.model.is_none() {
                extras.wake(burst.kind as usize, self.ring.awake);
            }
        }
        self.extras.pass(delta, self.ring.clock, &self.looks);
        if self.ring.used > 0 {
            let slot = gpu.frame_slot();
            gpu.write(self.kind_buffers[slot], 0, cast_slice(&self.kinds))?;
            gpu.write(self.burst_buffers[slot], 0, cast_slice(&self.spawning))?;
            self.extras.upload(gpu, self.ring.capacity)?;
        }
        Ok(())
    }

    pub fn fill(&self, gpu: &Gpu, data: &mut FrameData) -> Result<()> {
        let slot = gpu.frame_slot();
        data.particles = gpu.address(self.pool)?;
        data.particle_kinds = gpu.address(self.kind_buffers[slot])?;
        data.particle_bursts = gpu.address(self.burst_buffers[slot])?;
        data.particle_count = self.ring.used;
        data.particle_head = self.extras.head();
        data.particle_flags = self.extras.flags();
        Ok(())
    }

    pub fn spawns(&self) -> impl Iterator<Item = (u32, u32)> {
        (0..)
            .zip(&self.spawning)
            .map(|(index, burst)| (index, burst.count.div_ceil(GROUP)))
    }

    pub fn gathers(&self) -> bool {
        self.ring.used > 0 && self.extras.flags() != 0
    }

    pub fn groups(&self) -> u32 {
        self.ring.used.div_ceil(GROUP)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_replaces_the_oldest_and_empties_when_all_are_gone() {
        let mut ring = Ring {
            capacity: 100,
            ..Ring::default()
        };
        ring.pass(0.1);
        assert_eq!((ring.take(60, 1.0), ring.used), (0, 60));
        ring.pass(0.1);
        assert_eq!((ring.take(60, 2.0), ring.used, ring.next), (60, 100, 20));
        ring.pass(1.5);
        assert_eq!(ring.used, 100);
        ring.pass(1.0);
        assert_eq!((ring.used, ring.next), (0, 0));
    }
}
