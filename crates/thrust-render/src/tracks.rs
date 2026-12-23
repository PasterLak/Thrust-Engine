use thrust_core::Result;
use thrust_core::bytemuck::{self, Pod, Zeroable};
use thrust_core::math::{Vec2, Vec3};
use thrust_gpu::{BlasGeometry, BlasId, BufferId, BufferKind, Gpu};

const PRINTS: usize = 64;
pub(crate) const SLOTS: usize = 6;
const VERTEX_BYTES: u64 = size_of::<thrust_asset::Vertex>() as u64;
const FARTHEST: f32 = 6.0;
const STALE_AFTER: f32 = 0.5;
const RECOVERY: f32 = 60.0;
const SHIFT: f32 = 0.04;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Footprint {
    pub place: Vec3,
    pub heading: Vec2,
    pub left: bool,
    pub wet: f32,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct PrintRecord {
    place: Vec2,
    heading: Vec2,
    height: f32,
    time: f32,
    wet: f32,
    side: f32,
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
struct TrackData {
    slots: [SlotRecord; SLOTS],
    prints: [PrintRecord; PRINTS],
    center: Vec2,
    radius: f32,
    count: u32,
    walker: Vec2,
    reach: f32,
    standing: f32,
}

#[derive(Clone, Copy)]
pub(crate) struct Lawn {
    pub instance: u32,
    pub source: u32,
    pub vertices: u32,
    pub triangles: u32,
    pub center: Vec2,
    pub extent: f32,
}

#[derive(Clone, Copy)]
struct Slot {
    blas: BlasId,
    lawn: Option<u32>,
    walker: Vec2,
    time: f32,
    ready: bool,
}

pub(crate) struct Tracks {
    data: TrackData,
    buffers: [BufferId; 2],
    lawns: Vec<Lawn>,
    slots: Vec<Slot>,
    searched: Vec2,
    groups: u32,
    pending: Option<(u32, BlasId)>,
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
                ready: false,
            });
        }
        let size = size_of::<TrackData>() as u64;
        Ok(Self {
            data,
            buffers: [
                gpu.create_buffer(size, BufferKind::Upload)?,
                gpu.create_buffer(size, BufferKind::Upload)?,
            ],
            lawns,
            slots,
            searched: Vec2::splat(f32::MAX),
            groups: vertices.max(triangles).div_ceil(64),
            pending: None,
        })
    }

    pub fn tread(&mut self, print: Footprint, time: f32) {
        self.data.prints.copy_within(..PRINTS - 1, 1);
        self.data.prints[0] = PrintRecord {
            place: Vec2::new(print.place.x, print.place.z),
            heading: print.heading.normalize_or(Vec2::X),
            height: print.place.y,
            time,
            wet: print.wet,
            side: if print.left { 1.0 } else { -1.0 },
        };
        self.data.count = (self.data.count + 1).min(PRINTS as u32);
        let prints = &self.data.prints[..self.data.count as usize];
        let (low, high) = prints.iter().fold(
            (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
            |(low, high), print| (low.min(print.place), high.max(print.place)),
        );
        self.data.center = (low + high) * 0.5;
        self.data.radius = low.distance(high) * 0.5 + 0.2;
    }

    pub fn stand(&mut self, place: Option<Vec3>) {
        self.data.standing = f32::from(place.is_some());
        if let Some(place) = place {
            self.data.walker = Vec2::new(place.x, place.z);
        }
    }

    pub fn update(&mut self, time: f32) {
        self.pending = None;
        if self.slots.is_empty() {
            return;
        }
        let walker = self.data.walker;
        if walker.distance(self.searched) > SHIFT {
            self.searched = walker;
            self.choose(walker);
        }
        let recent = self.data.count > 0 && time - self.data.prints[0].time < RECOVERY;
        let urgency = |slot: &Slot| {
            if slot.lawn.is_none() {
                0.0
            } else if !slot.ready {
                f32::MAX
            } else if slot.walker.distance(walker) > SHIFT || (recent && time - slot.time > STALE_AFTER) {
                1.0 + time - slot.time
            } else {
                0.0
            }
        };
        let next = (0..self.slots.len())
            .max_by(|a, b| urgency(&self.slots[*a]).total_cmp(&urgency(&self.slots[*b])))
            .filter(|index| urgency(&self.slots[*index]) > 0.0);
        if let Some(index) = next {
            let slot = &mut self.slots[index];
            (slot.walker, slot.time, slot.ready) = (walker, time, true);
            self.pending = Some((index as u32, slot.blas));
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
            let gap = (walker.distance(lawn.center) - lawn.extent).max(0.0);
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

    pub fn pending(&self) -> Option<(u32, BlasId, u32)> {
        self.pending.map(|(slot, blas)| (slot, blas, self.groups))
    }

    pub fn address(&self, gpu: &Gpu) -> Result<u64> {
        gpu.address(self.buffers[gpu.frame_slot()])
    }
}
