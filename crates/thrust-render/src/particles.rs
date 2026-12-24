use crate::frame::FrameData;
use crate::live::{limit, unknown};
use thrust_core::Result;
use thrust_core::bytemuck::{Pod, Zeroable, cast_slice};
use thrust_core::math::Vec3;
use thrust_gpu::{BufferId, BufferKind, Gpu};

const COPIES: usize = 2;
const GROUP: u32 = 64;
const PARTICLE_BYTES: u64 = 48;
pub(crate) const MAX_PARTICLES: usize = 1 << 20;
pub(crate) const MAX_KINDS: usize = 64;
pub(crate) const MAX_BURSTS: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ParticleShape {
    #[default]
    Soft,
    Streak,
    Chip,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Impact {
    #[default]
    Pass,
    Vanish,
    Stick,
    Bounce(f32),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ParticleKind {
    pub shape: ParticleShape,
    pub color: [Vec3; 2],
    pub size: [f32; 2],
    pub glow: f32,
    pub opacity: f32,
    pub gravity: f32,
    pub drag: f32,
    pub wind: f32,
    pub impact: Impact,
    pub stretch: f32,
    pub spin: f32,
    pub fade: f32,
}

impl Default for ParticleKind {
    fn default() -> Self {
        Self {
            shape: ParticleShape::Soft,
            color: [Vec3::ONE; 2],
            size: [0.05; 2],
            glow: 0.0,
            opacity: 1.0,
            gravity: 1.0,
            drag: 0.2,
            wind: 0.0,
            impact: Impact::Pass,
            stretch: 0.0,
            spin: 0.0,
            fade: 0.3,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Burst {
    pub kind: usize,
    pub count: u32,
    pub position: Vec3,
    pub radius: f32,
    pub direction: Vec3,
    pub spread: f32,
    pub speed: [f32; 2],
    pub life: [f32; 2],
}

impl Default for Burst {
    fn default() -> Self {
        Self {
            kind: 0,
            count: 1,
            position: Vec3::ZERO,
            radius: 0.0,
            direction: Vec3::Y,
            spread: std::f32::consts::PI,
            speed: [1.0; 2],
            life: [1.0; 2],
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ParticleRoom {
    pub kinds: Vec<ParticleKind>,
    pub capacity: usize,
}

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
    padding: [u32; 2],
}

#[derive(Clone, Copy, Pod, Zeroable, Debug, PartialEq)]
#[repr(C)]
struct BurstRecord {
    position: Vec3,
    radius: f32,
    direction: Vec3,
    spread: f32,
    speed: [f32; 2],
    life: [f32; 2],
    kind: u32,
    first: u32,
    count: u32,
    capacity: u32,
}

#[derive(Default)]
struct Ring {
    capacity: u32,
    next: u32,
    used: u32,
    clock: f64,
    awake: f64,
}

impl Ring {
    fn pass(&mut self, delta: f32) {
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
}

pub(crate) struct Particles {
    ring: Ring,
    kinds: Vec<KindRecord>,
    queued: Vec<BurstRecord>,
    spawning: Vec<BurstRecord>,
    pub pool: BufferId,
    kind_buffers: [BufferId; COPIES],
    burst_buffers: [BufferId; COPIES],
}

impl KindRecord {
    fn new(kind: &ParticleKind) -> Self {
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
            padding: [0; 2],
        }
    }
}

impl Particles {
    pub fn new(gpu: &mut Gpu, room: &ParticleRoom) -> Result<Self> {
        if room.kinds.len() > MAX_KINDS {
            return Err(limit(&format!("more than {MAX_KINDS} kinds of particles")));
        }
        if room.capacity > MAX_PARTICLES {
            return Err(limit(&format!("more than {MAX_PARTICLES} particles")));
        }
        let capacity = room.capacity as u32;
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
            pool: gpu.create_buffer(u64::from(capacity.max(1)) * PARTICLE_BYTES, BufferKind::Device)?,
            kinds: room.kinds.iter().map(KindRecord::new).collect(),
            queued: Vec::with_capacity(bursts),
            spawning: Vec::with_capacity(bursts),
            ring: Ring {
                capacity,
                ..Ring::default()
            },
        })
    }

    pub fn set_kind(&mut self, index: usize, kind: &ParticleKind) -> Result<()> {
        let record = self
            .kinds
            .get_mut(index)
            .ok_or_else(|| unknown("kind of particles"))?;
        *record = KindRecord::new(kind);
        Ok(())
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
        });
        Ok(())
    }

    pub fn prepare(&mut self, gpu: &mut Gpu, delta: f32) -> Result<()> {
        self.ring.pass(delta);
        self.spawning.clear();
        std::mem::swap(&mut self.queued, &mut self.spawning);
        for burst in &mut self.spawning {
            burst.first = self.ring.take(burst.count, burst.life[0].max(burst.life[1]));
        }
        if self.ring.used > 0 {
            let slot = gpu.frame_slot();
            gpu.write(self.kind_buffers[slot], 0, cast_slice(&self.kinds))?;
            gpu.write(self.burst_buffers[slot], 0, cast_slice(&self.spawning))?;
        }
        Ok(())
    }

    pub fn fill(&self, gpu: &Gpu, data: &mut FrameData) -> Result<()> {
        let slot = gpu.frame_slot();
        data.particles = gpu.address(self.pool)?;
        data.particle_kinds = gpu.address(self.kind_buffers[slot])?;
        data.particle_bursts = gpu.address(self.burst_buffers[slot])?;
        data.particle_count = self.ring.used;
        Ok(())
    }

    pub fn spawns(&self) -> impl Iterator<Item = (u32, u32)> {
        (0..)
            .zip(&self.spawning)
            .map(|(index, burst)| (index, burst.count.div_ceil(GROUP)))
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
