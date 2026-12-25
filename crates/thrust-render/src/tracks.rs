use thrust_core::Result;
use thrust_core::bytemuck::{self, Pod, Zeroable};
use thrust_core::math::{Vec2, Vec3};
use thrust_gpu::{BlasGeometry, BlasId, BufferId, BufferKind, Gpu};

const PRINTS: usize = 64;
const SPLASHES: usize = 8;
pub(crate) const SLOTS: usize = 14;
const VERTEX_BYTES: u64 = size_of::<thrust_asset::Vertex>() as u64;
const FARTHEST: f32 = 6.0;
const STALE_AFTER: f32 = 0.5;
const RECOVERY: f32 = 60.0;
const SHIFT: f32 = 0.08;
const LONGEST_STRIDE: f32 = 0.3;
pub(crate) const PRESSERS: usize = 9;
const BODY_RADIUS: f32 = 0.3;
const BRISK: f32 = 1.5;
const NUDGE: f32 = 0.03;
const DENSE_PART: f32 = 0.85;
const CLOSE: f32 = 0.4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Footprint {
    pub place: Vec3,
    pub heading: Vec2,
    pub left: bool,
    pub wet: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Splash {
    pub place: Vec3,
    pub drift: Vec2,
    pub strength: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Presser {
    pub place: Vec3,
    pub radius: f32,
}

#[derive(Clone, Copy, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct PresserRecord {
    pub(crate) place: Vec2,
    pub(crate) height: f32,
    pub(crate) radius: f32,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct PrintRecord {
    pub(crate) place: Vec2,
    heading: Vec2,
    pub(crate) height: f32,
    time: f32,
    wet: f32,
    side: f32,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct SplashRecord {
    pub(crate) place: Vec2,
    drift: Vec2,
    pub(crate) height: f32,
    time: f32,
    strength: f32,
    seed: f32,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct SlotRecord {
    blas: u64,
    instance: u32,
    geometry: u32,
    source: u32,
    vertices: u32,
    triangles: u32,
    capacity: u32,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct TrackData {
    slots: [SlotRecord; SLOTS],
    pub(crate) prints: [PrintRecord; PRINTS],
    pub(crate) splashes: [SplashRecord; SPLASHES],
    pub(crate) center: Vec2,
    radius: f32,
    count: u32,
    pub(crate) walker: Vec2,
    reach: f32,
    standing: f32,
    pub(crate) pressers: [PresserRecord; PRESSERS],
    pub(crate) earlier: [PresserRecord; PRESSERS],
    stir: f32,
    unused: u32,
}

#[derive(Clone, Copy)]
pub(crate) struct Lawn {
    pub instance: u32,
    pub source: u32,
    pub vertices: u32,
    pub triangles: u32,
    pub center: Vec2,
    pub axis: Vec2,
    pub extent: f32,
}

impl Lawn {
    fn gap(&self, p: Vec2) -> f32 {
        let away = p - self.center;
        let local = Vec2::new(away.dot(self.axis), away.dot(self.axis.perp())).abs();
        (local - self.extent * DENSE_PART).max(Vec2::ZERO).length()
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Slot {
    blas: BlasId,
    lawn: Option<u32>,
    pub(crate) walker: Vec2,
    time: f32,
    nudges: u32,
    ready: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct Pending {
    pub slot: u32,
    pub blas: BlasId,
    pub fresh: bool,
    pub groups: u32,
}

pub(crate) struct Tracks {
    pub(crate) data: TrackData,
    buffers: [BufferId; 2],
    pub(crate) lawns: Vec<Lawn>,
    pub(crate) slots: Vec<Slot>,
    pub(crate) searched: Vec2,
    pub(crate) before: Vec2,
    groups: u32,
    pending: Option<Pending>,
    pub(crate) settled: [PresserRecord; PRESSERS],
    nudges: u32,
    time: f32,
}

pub(crate) struct Pool {
    pub vertices: u64,
    pub indices: u64,
    buffer: BufferId,
}

pub(crate) fn pool(gpu: &mut Gpu, lawns: &[Lawn]) -> Result<Vec<Pool>> {
    let Some((vertices, triangles)) = largest(lawns) else {
        return Ok(Vec::new());
    };
    let indices = u64::from(vertices) * VERTEX_BYTES;
    let size = indices + u64::from(triangles) * 12;
    (0..SLOTS)
        .map(|_| {
            let buffer = gpu.create_buffer_with(&vec![0; size as usize])?;
            let base = gpu.address(buffer)?;
            Ok(Pool {
                vertices: base,
                indices: base + indices,
                buffer,
            })
        })
        .collect()
}

fn largest(lawns: &[Lawn]) -> Option<(u32, u32)> {
    let vertices = lawns.iter().map(|lawn| lawn.vertices).max()?;
    let triangles = lawns.iter().map(|lawn| lawn.triangles).max()?;
    Some((vertices, triangles))
}

impl TrackData {
    fn add(&mut self, print: Footprint, time: f32) {
        self.prints.copy_within(..PRINTS - 1, 1);
        self.prints[0] = PrintRecord {
            place: Vec2::new(print.place.x, print.place.z),
            heading: print.heading.normalize_or(Vec2::X),
            height: print.place.y,
            time,
            wet: print.wet,
            side: if print.left { 1.0 } else { -1.0 },
        };
        self.count = (self.count + 1).min(PRINTS as u32);
        let prints = &self.prints[..self.count as usize];
        let (low, high) = prints.iter().fold(
            (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
            |(low, high), print| (low.min(print.place), high.max(print.place)),
        );
        self.center = (low + high) * 0.5;
        self.radius = low.distance(high) * 0.5 + 0.2;
    }
}

impl Tracks {
    pub fn new(gpu: &mut Gpu, lawns: Vec<Lawn>, pool: &[Pool], first: u32) -> Result<Self> {
        let mut data = TrackData::zeroed();
        let (vertices, triangles) = largest(&lawns).unwrap_or((0, 0));
        let mut slots = Vec::with_capacity(pool.len());
        for (index, place) in pool.iter().enumerate() {
            let blas = gpu.create_dynamic_blas(&[BlasGeometry {
                vertices: place.buffer,
                vertex_offset: 0,
                vertex_stride: VERTEX_BYTES,
                vertex_count: vertices,
                indices: place.buffer,
                index_offset: place.indices - place.vertices,
                index_count: triangles * 3,
                opaque: true,
            }])?;
            data.slots[index] = SlotRecord {
                blas: gpu.blas_address(blas),
                instance: u32::MAX,
                geometry: first + index as u32,
                capacity: triangles,
                ..SlotRecord::zeroed()
            };
            slots.push(Slot {
                blas,
                lawn: None,
                walker: Vec2::ZERO,
                time: 0.0,
                nudges: 0,
                ready: false,
            });
        }
        let size = size_of::<TrackData>() as u64;
        Ok(Self {
            data,
            buffers: [
                gpu.create_buffer(size, BufferKind::Shared)?,
                gpu.create_buffer(size, BufferKind::Shared)?,
            ],
            lawns,
            slots,
            searched: Vec2::splat(f32::MAX),
            before: Vec2::ZERO,
            groups: vertices.max(triangles).div_ceil(64),
            pending: None,
            settled: [PresserRecord::zeroed(); PRESSERS],
            nudges: 0,
            time: 0.0,
        })
    }

    pub fn tread(&mut self, print: Footprint, time: f32) {
        self.data.add(print, time);
    }

    pub fn splash(&mut self, splash: Splash, time: f32) {
        self.data.splashes.copy_within(..SPLASHES - 1, 1);
        self.data.splashes[0] = SplashRecord {
            place: Vec2::new(splash.place.x, splash.place.z),
            drift: splash.drift,
            height: splash.place.y,
            time,
            strength: splash.strength,
            seed: (time * 7.31 + splash.place.x).fract().abs(),
        };
    }

    pub fn stand(&mut self, place: Option<Vec3>) {
        self.data.standing = f32::from(place.is_some());
        if let Some(place) = place {
            self.data.walker = Vec2::new(place.x, place.z);
        }
        self.data.pressers[0] = place.map_or(PresserRecord::zeroed(), |place| PresserRecord {
            place: Vec2::new(place.x, place.z),
            height: place.y,
            radius: BODY_RADIUS,
        });
    }

    pub fn press(&mut self, objects: impl Iterator<Item = Presser>) {
        self.data.pressers[1..].fill(PresserRecord::zeroed());
        for (slot, object) in self.data.pressers[1..].iter_mut().zip(objects) {
            *slot = PresserRecord {
                place: Vec2::new(object.place.x, object.place.z),
                height: object.place.y,
                radius: object.radius,
            };
        }
    }

    fn stir(&mut self, stride: f32, time: f32) {
        let delta = (time - self.time).clamp(1e-3, 0.1);
        self.time = time;
        let brisk = if stride > LONGEST_STRIDE {
            0.0
        } else {
            (stride / delta / BRISK).min(1.0)
        };
        self.data.stir += (brisk - self.data.stir) * (delta * 5.0).min(1.0);
        let nudged = self.data.pressers[1..]
            .iter()
            .zip(&self.settled[1..])
            .any(|(now, then)| now.radius != then.radius || now.place.distance(then.place) > NUDGE);
        if nudged {
            self.settled = self.data.pressers;
            self.nudges = self.nudges.wrapping_add(1);
        }
    }

    pub fn finish(&mut self) {
        self.data.earlier = self.data.pressers;
    }

    pub fn update(&mut self, time: f32) {
        self.pending = None;
        let walker = self.data.walker;
        let stride = walker.distance(self.before);
        self.before = walker;
        self.stir(stride, time);
        if self.slots.is_empty() {
            return;
        }
        if stride > LONGEST_STRIDE {
            return;
        }
        if walker.distance(self.searched) > SHIFT {
            self.searched = walker;
            self.choose(walker);
        }
        let recent = self.data.count > 0 && time - self.data.prints[0].time < RECOVERY;
        let nudges = self.nudges;
        let lawns = &self.lawns;
        let urgency = |slot: &Slot| {
            let Some(lawn) = slot.lawn else { return 0.0 };
            let gap = lawns[lawn as usize].gap(walker);
            if !slot.ready {
                1e6 / (CLOSE + gap)
            } else if slot.nudges != nudges
                || slot.walker.distance(walker) > SHIFT
                || (recent && time - slot.time > STALE_AFTER)
            {
                (0.1 + time - slot.time) / (CLOSE + gap)
            } else {
                0.0
            }
        };
        let next = (0..self.slots.len())
            .max_by(|a, b| urgency(&self.slots[*a]).total_cmp(&urgency(&self.slots[*b])))
            .filter(|index| urgency(&self.slots[*index]) > 0.0);
        if let Some(index) = next {
            let slot = &mut self.slots[index];
            self.pending = Some(Pending {
                slot: index as u32,
                blas: slot.blas,
                fresh: !slot.ready,
                groups: self.groups,
            });
            (slot.walker, slot.time, slot.nudges, slot.ready) = (walker, time, nudges, true);
        }
        for (slot, record) in self.slots.iter().zip(&mut self.data.slots) {
            let lawn = slot
                .lawn
                .filter(|_| slot.ready)
                .map(|index| self.lawns[index as usize]);
            record.instance = lawn.map_or(u32::MAX, |lawn| lawn.instance);
            if let Some(lawn) = lawn {
                (record.source, record.vertices, record.triangles) =
                    (lawn.source, lawn.vertices, lawn.triangles);
            }
        }
    }

    fn choose(&mut self, walker: Vec2) {
        let mut nearest = [(FARTHEST, None); SLOTS + 1];
        for (index, lawn) in self.lawns.iter().enumerate() {
            let gap = lawn.gap(walker);
            if gap < nearest[SLOTS].0 {
                let place = nearest.partition_point(|(other, _)| *other <= gap);
                nearest.copy_within(place..SLOTS, place + 1);
                nearest[place] = (gap, Some(index as u32));
            }
        }
        self.data.reach = nearest[SLOTS].0;
        let wanted = &nearest[..SLOTS];
        for slot in &mut self.slots {
            if !wanted
                .iter()
                .any(|(_, lawn)| lawn.is_some() && *lawn == slot.lawn)
            {
                (slot.lawn, slot.ready) = (None, false);
            }
        }
        for (_, lawn) in wanted.iter().filter(|(_, lawn)| lawn.is_some()) {
            if self.slots.iter().all(|slot| slot.lawn != *lawn)
                && let Some(free) = self.slots.iter_mut().find(|slot| slot.lawn.is_none())
            {
                free.lawn = *lawn;
            }
        }
    }

    pub fn upload(&self, gpu: &mut Gpu) -> Result<()> {
        gpu.write(self.buffers[gpu.frame_slot()], 0, bytemuck::bytes_of(&self.data))
    }

    pub fn pending(&self) -> Option<Pending> {
        self.pending
    }

    pub fn address(&self, gpu: &Gpu) -> Result<u64> {
        gpu.address(self.buffers[gpu.frame_slot()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn print_at(x: f32) -> Footprint {
        Footprint {
            place: Vec3::new(x, 1.0, 0.0),
            heading: Vec2::X,
            left: false,
            wet: 0.0,
        }
    }

    #[test]
    fn a_turned_lawn_is_measured_along_its_own_sides() {
        let lawn = Lawn {
            instance: 0,
            source: 0,
            vertices: 0,
            triangles: 0,
            center: Vec2::new(3.0, 0.0),
            axis: Vec2::from_angle(std::f32::consts::FRAC_PI_4),
            extent: 1.0 / DENSE_PART,
        };
        assert_eq!(lawn.gap(Vec2::new(4.3, 0.0)), 0.0);
        assert!((lawn.gap(Vec2::new(3.0, 0.0) + lawn.axis * 1.5) - 0.5).abs() < 1e-5);
    }

    #[test]
    fn the_newest_prints_are_kept_inside_the_bounds() {
        let mut trail = TrackData::zeroed();
        for step in 0..PRINTS + 8 {
            trail.add(print_at(step as f32), step as f32);
        }
        assert_eq!(trail.count as usize, PRINTS);
        assert_eq!(trail.prints[0].place.x, (PRINTS + 7) as f32);
        assert_eq!(trail.prints[PRINTS - 1].place.x, 8.0);
        assert!(
            trail
                .prints
                .iter()
                .all(|print| print.place.distance(trail.center) < trail.radius)
        );
    }
}
