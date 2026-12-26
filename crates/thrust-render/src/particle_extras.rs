use crate::crowd::NEUTRAL_TINT;
use crate::lamps::Lamps;
use crate::live::limit;
use crate::loading::InstanceRecord;
use crate::particles::{MAX_PARTICLES, Ring};
use crate::scene::{ParticleExtras, ParticleKind, SceneDesc, SceneMesh};
use crate::tree::Bounds;
use thrust_asset::bounding_sphere;
use thrust_core::Result;
use thrust_core::bytemuck::{Pod, Zeroable, bytes_of, cast_slice};
use thrust_core::math::Vec3;
use thrust_gpu::{BOX_BYTES, BlasId, BufferId, BufferKind, Gpu};
use thrust_scene::Glows;

pub(crate) const MAX_GLOWS: usize = 64;
const MAX_MODELS: usize = 1 << 16;
const SUM_BYTES: usize = 32;
const TRAIL_BYTES: usize = 8 * 12;
const TRACED: u32 = 1;
const SHADING: u32 = 2;
const LIGHTING: u32 = 4;
const MODEL: u32 = 9;
const BOXES: u32 = 10;
const SEEN_BY_RAYS: u32 = 128;

#[derive(Clone, Copy, Pod, Zeroable, Debug)]
#[repr(C)]
struct SpotRecord {
    origin: Vec3,
    reach: f32,
    peak: f32,
    radius: f32,
    padding: [u32; 2],
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct HeadRecord {
    boxes: u64,
    sums: u64,
    trails: u64,
    trail_owners: u64,
    model_owners: u64,
    trail_count: u32,
    model_count: u32,
    lamp_count: u32,
    first_lamp: u32,
    unit: f32,
    padding: u32,
    shape: u64,
}

pub(crate) struct Extras {
    pub traced: Option<BlasId>,
    pub glows: Glows,
    spots: Vec<SpotRecord>,
    pub trails: Ring,
    pub models: Ring,
    pub first_lamp: usize,
    awake: Vec<f64>,
    flags: u32,
    heads: Option<[BufferId; 2]>,
    boxes: u64,
    sums: u64,
    places: [u64; 3],
    head: u64,
}

pub(crate) fn reach_of(mesh: &SceneMesh) -> f32 {
    let vertices = mesh.parts.iter().flat_map(|(_, part)| part.vertices.iter());
    bounding_sphere(vertices).1
}

pub(crate) fn reserve(desc: &SceneDesc, instances: &mut Vec<InstanceRecord>) -> usize {
    let wanted = desc.particle_extras;
    if desc.particles.capacity == 0 {
        return 0;
    }
    instances.extend((0..wanted.models).map(|slot| floating(MODEL, slot, 0)));
    if wanted.traced {
        instances.push(floating(BOXES, 0, SEEN_BY_RAYS));
    }
    wanted.models
}

fn floating(kind: u32, slot: usize, mask: u32) -> InstanceRecord {
    InstanceRecord {
        packed: mask << 24,
        kind,
        motion: [slot as f32, 0.0, 0.0, 0.0],
        tint: NEUTRAL_TINT,
        ..InstanceRecord::zeroed()
    }
}

impl Lamps {
    fn glow(&mut self, index: usize, bounds: Option<Bounds>) {
        self.moved |= self.bounds[index] != bounds;
        self.bounds[index] = bounds;
    }
}

impl Extras {
    pub fn new(gpu: &mut Gpu, desc: &SceneDesc, lamps: &Lamps) -> Result<Self> {
        let (wanted, kinds) = (&desc.particle_extras, desc.particles.kinds.len());
        let capacity = desc.particles.capacity.min(MAX_PARTICLES) as u32;
        if wanted.lamps > MAX_GLOWS {
            return Err(limit(&format!("more than {MAX_GLOWS} lamps of particles")));
        }
        if wanted.models > MAX_MODELS || wanted.trails > MAX_PARTICLES {
            return Err(limit("more models or trails of particles"));
        }
        let ring = |count: usize| Ring::new(if capacity == 0 { 0 } else { count as u32 });
        let lit = if capacity == 0 { 0 } else { wanted.lamps };
        let mut extras = Self {
            traced: None,
            spots: vec![SpotRecord::zeroed(); lit],
            glows: Glows::new(lit),
            trails: ring(wanted.trails),
            models: ring(wanted.models),
            first_lamp: lamps.count() as usize - wanted.lamps,
            awake: vec![0.0; kinds],
            flags: 0,
            heads: None,
            boxes: 0,
            sums: 0,
            places: [0; 3],
            head: 0,
        };
        if capacity == 0 || *wanted == ParticleExtras::default() {
            return Ok(extras);
        }
        let mut blank = |bytes: usize| -> Result<(BufferId, u64)> {
            let buffer = gpu.create_buffer_with(&vec![0; bytes])?;
            Ok((buffer, gpu.address(buffer)?))
        };
        extras.sums = blank(wanted.lamps.max(1) * SUM_BYTES)?.1;
        extras.places = [
            blank(wanted.trails.max(1) * TRAIL_BYTES)?.1,
            blank(wanted.trails.max(1) * 4)?.1,
            blank(wanted.models.max(1) * 4)?.1,
        ];
        let bytes = (size_of::<HeadRecord>() + MAX_GLOWS * size_of::<SpotRecord>()) as u64;
        extras.heads = Some([
            gpu.create_buffer(bytes, BufferKind::Upload)?,
            gpu.create_buffer(bytes, BufferKind::Upload)?,
        ]);
        if wanted.traced && gpu.caps().rays {
            let boxes = gpu.create_buffer(u64::from(capacity) * BOX_BYTES, BufferKind::Device)?;
            extras.boxes = gpu.address(boxes)?;
            extras.traced = Some(gpu.create_boxes(boxes, capacity)?);
        }
        Ok(extras)
    }

    pub fn wanted(&self) -> bool {
        self.heads.is_some()
    }

    pub fn pass(&mut self, delta: f32, clock: f64, looks: &[ParticleKind]) {
        self.trails.pass(delta);
        self.models.pass(delta);
        self.glows.pass(delta, clock);
        for (spot, glow) in self.spots.iter_mut().zip(self.glows.slots()) {
            *spot = glow.map_or(SpotRecord::zeroed(), |glow| SpotRecord {
                origin: glow.origin,
                reach: glow.reach,
                peak: glow.peak,
                radius: glow.radius,
                padding: [0; 2],
            });
        }
        self.flags = 0;
        for (until, look) in self.awake.iter().zip(looks) {
            if *until >= clock && self.traced.is_some() {
                self.flags |= TRACED | if look.opacity > 0.0 { SHADING } else { 0 };
            }
        }
        if !self.glows.slots().is_empty() {
            self.flags |= LIGHTING;
        }
    }

    pub fn wake(&mut self, kind: usize, until: f64) {
        if let Some(awake) = self.awake.get_mut(kind) {
            *awake = f64::max(*awake, until);
        }
    }

    pub fn flags(&self) -> u32 {
        self.flags
    }

    pub fn is_traced(&self) -> bool {
        self.flags & TRACED != 0
    }

    pub fn light(&self, lamps: &mut Lamps) {
        lamps.glows = 0;
        for (index, glow) in self.glows.slots().iter().enumerate() {
            let bounds = glow.map(|glow| Bounds::ball(glow.origin, glow.reach + glow.radius));
            lamps.glows += usize::from(bounds.is_some());
            lamps.glow(self.first_lamp + index, bounds);
        }
    }

    pub fn head(&self) -> u64 {
        self.head
    }

    pub fn upload(&mut self, gpu: &mut Gpu, capacity: u32) -> Result<()> {
        let Some(heads) = self.heads else { return Ok(()) };
        let buffer = heads[gpu.frame_slot()];
        let head = HeadRecord {
            boxes: self.boxes,
            sums: self.sums,
            trails: self.places[0],
            trail_owners: self.places[1],
            model_owners: self.places[2],
            trail_count: self.trails.capacity,
            model_count: self.models.capacity,
            lamp_count: self.glows.slots().len() as u32,
            first_lamp: self.first_lamp as u32,
            unit: (1u32 << 30) as f32 / capacity.max(1) as f32,
            padding: 0,
            shape: self.traced.map_or(0, |shape| gpu.blas_address(shape)),
        };
        gpu.write(buffer, 0, bytes_of(&head))?;
        let after = size_of::<HeadRecord>() as u64;
        gpu.write(buffer, after, cast_slice(&self.spots))?;
        self.head = gpu.address(buffer)?;
        Ok(())
    }

    pub fn trail_address(&self) -> u64 {
        self.places[0]
    }
}
