use crate::crowd::NEUTRAL_TINT;
use crate::lamps::Lamps;
use crate::live::limit;
use crate::loading::InstanceRecord;
use crate::particles::{MAX_PARTICLES, Ring};
use crate::scene::{Burst, ParticleExtras, ParticleKind, SceneDesc, SceneMesh};
use crate::tree::Bounds;
use thrust_asset::bounding_sphere;
use thrust_core::Result;
use thrust_core::bytemuck::{Pod, Zeroable, bytes_of, cast_slice};
use thrust_core::math::Vec3;
use thrust_gpu::{BOX_BYTES, BlasId, BufferId, BufferKind, Gpu};

pub(crate) const MAX_GLOWS: usize = 64;
const MAX_MODELS: usize = 1 << 16;
const NOBODY: u32 = 255;
const SUM_BYTES: usize = 32;
const TRAIL_BYTES: usize = 8 * 12;
const SAME_PLACE: f32 = 1.0;
const FARTHEST: f32 = 200.0;
const FAINT: f32 = 0.01;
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

#[derive(Clone, Copy, Debug)]
struct Glow {
    kind: usize,
    origin: Vec3,
    reach: f32,
    peak: f32,
    power: f32,
    life: f32,
    radius: f32,
    until: f64,
}

pub(crate) struct Glows {
    slots: Vec<Option<Glow>>,
    records: Vec<SpotRecord>,
}

pub(crate) struct Extras {
    pub traced: Option<BlasId>,
    pub glows: Glows,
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

fn brightness(kind: &ParticleKind, burst: &Burst) -> f32 {
    let color = kind.color[0].max(kind.color[1]).max_element();
    let radius = kind.size[0].max(kind.size[1]) * 0.65;
    let swept = burst.speed[0].max(burst.speed[1]) * kind.stretch;
    kind.glow * color * radius * (radius + swept * std::f32::consts::FRAC_2_PI) / 3.0
}

fn travel(kind: &ParticleKind, burst: &Burst) -> f32 {
    let life = burst.life[0].max(burst.life[1]);
    let thrown = burst.speed[0].max(burst.speed[1]) * life;
    let fallen = 0.5 * 9.81 * kind.gravity.abs() * life * life;
    (burst.radius + thrown + fallen + kind.wind.min(1.0) * 6.0 * life).clamp(0.1, FARTHEST)
}

impl Glows {
    fn new(count: usize) -> Self {
        Self {
            slots: vec![None; count],
            records: vec![SpotRecord::zeroed(); count],
        }
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    fn choose(&self, burst: &Burst) -> Option<usize> {
        let near = burst.radius.max(SAME_PLACE);
        let gap = |slot: &Option<Glow>| {
            slot.filter(|glow| glow.kind == burst.kind)
                .map(|glow| glow.origin.distance(burst.position))
        };
        let gaps = || {
            let slots = self.slots.iter().enumerate();
            slots.filter_map(|(index, slot)| Some((index, gap(slot)?)))
        };
        let nearest = gaps().min_by(|a, b| a.1.total_cmp(&b.1));
        nearest
            .filter(|(_, gap)| *gap <= near)
            .map(|(index, _)| index)
            .or_else(|| self.slots.iter().position(Option::is_none))
            .or(nearest.map(|(index, _)| index))
    }

    pub fn join(&mut self, kind: &ParticleKind, burst: &Burst, clock: f64) -> u32 {
        if kind.glow <= 0.0 || kind.model.is_some() {
            return NOBODY;
        }
        let Some(index) = self.choose(burst) else {
            return NOBODY;
        };
        let life = burst.life[0].max(burst.life[1]);
        let peak = brightness(kind, burst);
        let glow = self.slots[index].get_or_insert(Glow {
            kind: burst.kind,
            origin: burst.position,
            reach: 0.0,
            peak,
            power: 0.0,
            life,
            radius: 0.0,
            until: 0.0,
        });
        let gap = glow.origin.distance(burst.position);
        glow.reach = glow.reach.max(travel(kind, burst) + gap).min(FARTHEST);
        glow.peak = glow.peak.max(peak);
        glow.life = glow.life.max(life);
        glow.power += peak * burst.count as f32;
        glow.until = glow.until.max(clock + f64::from(life) + 0.1);
        index as u32
    }

    fn pass(&mut self, delta: f32, clock: f64) {
        for (slot, record) in self.slots.iter_mut().zip(&mut self.records) {
            if slot.is_some_and(|glow| glow.until < clock) {
                *slot = None;
            }
            *record = SpotRecord::zeroed();
            let Some(glow) = slot else { continue };
            glow.power *= (-delta / glow.life.max(1e-3)).exp();
            let wanted = (glow.power * 2.0 / FAINT).sqrt().max(0.5);
            if wanted > glow.radius || wanted < glow.radius * 0.4 {
                glow.radius = wanted * 1.25;
            }
            *record = SpotRecord {
                origin: glow.origin,
                reach: glow.reach,
                peak: glow.peak,
                radius: glow.radius,
                padding: [0; 2],
            };
        }
    }

    pub fn bounds(&self) -> impl Iterator<Item = Option<Bounds>> {
        let slots = self.slots.iter();
        slots.map(|slot| slot.map(|glow| Bounds::ball(glow.origin, glow.reach + glow.radius)))
    }

    pub fn shift(&mut self, way: Vec3) {
        for glow in self.slots.iter_mut().flatten() {
            glow.origin -= way;
        }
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
        let mut extras = Self {
            traced: None,
            glows: Glows::new(if capacity == 0 { 0 } else { wanted.lamps }),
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
        self.flags = 0;
        for (until, look) in self.awake.iter().zip(looks) {
            if *until >= clock && self.traced.is_some() {
                self.flags |= TRACED | if look.opacity > 0.0 { SHADING } else { 0 };
            }
        }
        if self.glows.len() > 0 {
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
        for (index, bounds) in self.glows.bounds().enumerate() {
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
            lamp_count: self.glows.len() as u32,
            first_lamp: self.first_lamp as u32,
            unit: (1u32 << 30) as f32 / capacity.max(1) as f32,
            padding: 0,
            shape: self.traced.map_or(0, |shape| gpu.blas_address(shape)),
        };
        gpu.write(buffer, 0, bytes_of(&head))?;
        let after = size_of::<HeadRecord>() as u64;
        gpu.write(buffer, after, cast_slice(&self.glows.records))?;
        self.head = gpu.address(buffer)?;
        Ok(())
    }

    pub fn trail_address(&self) -> u64 {
        self.places[0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_core::math::vec3;

    fn fire() -> ParticleKind {
        ParticleKind {
            glow: 20.0,
            ..ParticleKind::default()
        }
    }

    fn at(x: f32) -> Burst {
        Burst {
            count: 10,
            position: vec3(x, 0.0, 0.0),
            ..Burst::default()
        }
    }

    #[test]
    fn a_stream_keeps_its_lamp_and_other_places_get_their_own() {
        let mut glows = Glows::new(2);
        assert_eq!(glows.join(&fire(), &at(0.0), 0.0), 0);
        assert_eq!(glows.join(&fire(), &at(0.5), 0.1), 0);
        assert_eq!(glows.join(&fire(), &at(9.0), 0.1), 1);
        assert_eq!(glows.join(&fire(), &at(8.0), 0.1), 1);
        assert_eq!(glows.join(&fire(), &at(6.0), 0.1), 1);
        let dark = ParticleKind::default();
        assert_eq!(glows.join(&dark, &at(0.0), 0.1), NOBODY);
        glows.pass(1.5, 1.5);
        assert!(glows.bounds().all(|bounds| bounds.is_none()));
    }

    #[test]
    fn every_particle_stays_inside_the_bounds_of_its_lamp() {
        let kind = fire();
        let burst = Burst {
            speed: [2.0, 6.0],
            life: [1.0, 2.0],
            ..at(1.0)
        };
        let mut glows = Glows::new(1);
        glows.join(&kind, &burst, 0.0);
        glows.pass(0.0, 0.0);
        let bounds = glows.bounds().next().flatten().unwrap();
        for step in 0..=20 {
            let time = step as f32 * 0.1;
            let place = burst.position + vec3(1.0, 1.0, 0.0).normalize() * (6.0 * time);
            let place = place - Vec3::Y * (0.5 * 9.81 * time * time);
            assert!(place.cmpge(bounds.low).all() && place.cmple(bounds.high).all());
        }
    }

    #[test]
    fn a_steady_fire_does_not_move_its_bounds() {
        let mut glows = Glows::new(1);
        let mut seen = Vec::new();
        for frame in 0..600 {
            glows.join(&fire(), &at(0.0), f64::from(frame) / 60.0);
            glows.pass(1.0 / 60.0, f64::from(frame) / 60.0);
            seen.push(glows.bounds().next().flatten());
        }
        assert!(seen[300..].windows(2).all(|pair| pair[0] == pair[1]));
    }
}
