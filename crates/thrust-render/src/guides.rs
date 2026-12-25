use crate::crowd::{Crowd, NEUTRAL_TINT};
use thrust_core::Result;
use thrust_core::bytemuck::{self, Pod, Zeroable};
use thrust_core::math::Affine3A;
use thrust_gpu::{BufferId, BufferKind, Gpu};

pub(crate) const COPIES: u32 = 2;
const HELD: u32 = 64;

pub(crate) type Shape = (u64, u32);

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct GuideRecord {
    pub now: [f32; 12],
    pub before: [f32; 12],
    pub packed: u32,
    pub tint: [u8; 4],
    pub blas: u64,
}

impl GuideRecord {
    fn place(&mut self, transform: Option<Affine3A>, packed: u32) {
        let Some(transform) = transform else {
            self.packed &= 0x00ff_ffff;
            return;
        };
        self.now = matrix_rows(&transform);
        if self.packed >> 24 == 0 {
            self.before = self.now;
        }
        self.packed = packed;
    }
}

#[derive(Default)]
pub(crate) struct GuideList {
    pub(crate) records: Vec<GuideRecord>,
    instances: Vec<u32>,
}

pub(crate) struct Guides {
    pub(crate) list: GuideList,
    packed: Vec<u32>,
    shapes: Vec<Option<Shape>>,
    guises: Vec<Shape>,
    spawned: usize,
    members: usize,
    buffers: [BufferId; COPIES as usize],
    pub(crate) stale: u32,
    used: usize,
}

impl GuideList {
    pub fn add(
        &mut self,
        instance: usize,
        transform: [f32; 12],
        (blas, geometry): (u64, u32),
        mask: u32,
    ) -> usize {
        self.instances.push(instance as u32);
        self.records.push(GuideRecord {
            now: transform,
            before: transform,
            packed: geometry | mask << 24,
            tint: NEUTRAL_TINT,
            blas,
        });
        self.records.len() - 1
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn reserve(&mut self, members: usize) -> usize {
        let first = self.records.len();
        self.records.resize(first + members, GuideRecord::zeroed());
        first
    }

    fn place(&mut self, instance: usize, transform: Option<Affine3A>, packed: &[u32]) -> bool {
        let Ok(slot) = self.instances.binary_search(&(instance as u32)) else {
            return false;
        };
        self.records[slot].place(transform, packed[slot]);
        true
    }

    fn pass_frame(&mut self, count: usize) {
        for record in &mut self.records[..count] {
            record.before = record.now;
        }
    }
}

impl Guides {
    pub fn new(
        gpu: &mut Gpu,
        mut list: GuideList,
        [room, ground, crowd]: [usize; 3],
        (shapes, guises): (Vec<Option<Shape>>, Vec<Shape>),
    ) -> Result<Self> {
        let spawned = list.reserve(room);
        list.reserve(ground);
        let members = list.reserve(crowd);
        let size = (list.records.len().max(1) * size_of::<GuideRecord>()) as u64;
        Ok(Self {
            used: crowd,
            spawned,
            members,
            packed: list.records[..members]
                .iter()
                .map(|record| record.packed)
                .collect(),
            shapes,
            guises,
            list,
            buffers: [
                gpu.create_buffer(size, BufferKind::Shared)?,
                gpu.create_buffer(size, BufferKind::Shared)?,
            ],
            stale: COPIES,
        })
    }

    pub fn place(&mut self, instance: usize, transform: Option<Affine3A>) {
        if self.list.place(instance, transform, &self.packed) {
            self.stale = COPIES + 1;
        }
    }

    pub fn hold(&mut self, instance: usize, transform: Affine3A) {
        if let Ok(slot) = self.list.instances.binary_search(&(instance as u32)) {
            let packed = self.packed[slot] & 0x00ff_ffff | HELD << 24;
            self.list.records[slot].place(Some(transform), packed);
            self.stale = COPIES + 1;
        }
    }

    pub fn holds(&self) -> bool {
        self.list.records[..self.members]
            .iter()
            .any(|record| record.packed >> 24 == HELD)
    }

    pub fn crowd(&mut self) -> Crowd<'_> {
        self.stale = COPIES + 1;
        Crowd::new(
            &mut self.list.records[self.members..],
            (&self.shapes, &self.guises),
            &mut self.used,
        )
    }

    pub fn unused(&self) -> usize {
        self.list.records.len() - self.members - self.used
    }

    pub fn shape(&self, mesh: usize) -> Option<Shape> {
        self.shapes.get(mesh).copied()?
    }

    pub fn spawned(&self) -> usize {
        self.spawned
    }

    pub fn spawn(&mut self, slot: usize, transform: Affine3A, (blas, geometry): (u64, u32), mask: u32) {
        let now = matrix_rows(&transform);
        let record = GuideRecord {
            now,
            before: now,
            packed: geometry | mask << 24,
            tint: NEUTRAL_TINT,
            blas,
        };
        self.packed[self.spawned + slot] = record.packed;
        self.list.records[self.spawned + slot] = record;
        self.stale = COPIES + 1;
    }

    pub fn place_spawned(&mut self, slot: usize, transform: Option<Affine3A>) {
        let index = self.spawned + slot;
        self.list.records[index].place(transform, self.packed[index]);
        self.stale = COPIES + 1;
    }
    pub fn upload(&mut self, gpu: &mut Gpu) -> Result<()> {
        if self.stale > 0 {
            self.stale -= 1;
            let buffer = self.buffers[gpu.frame_slot()];
            let count = self.members + self.used;
            gpu.write(buffer, 0, bytemuck::cast_slice(&self.list.records[..count]))?;
            self.list.pass_frame(count);
        }
        Ok(())
    }

    pub fn address(&self, gpu: &Gpu) -> Result<u64> {
        gpu.address(self.buffers[gpu.frame_slot()])
    }
}

pub(crate) fn matrix_rows(transform: &Affine3A) -> [f32; 12] {
    let columns = transform.to_cols_array_2d();
    std::array::from_fn(|index| columns[index % 4][index / 4])
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_core::math::Vec3;

    #[test]
    fn guided_instances_keep_their_last_place_for_motion_vectors() {
        let mut list = GuideList::default();
        let at = |x: f32| Affine3A::from_translation(Vec3::X * x);
        list.add(4, matrix_rows(&at(1.0)), (0, 7), 1);
        list.add(9, matrix_rows(&at(5.0)), (0, 8), 2);
        let packed = [7 | 1 << 24, 8 | 2 << 24];
        assert!(!list.place(5, Some(at(0.0)), &packed));
        assert!(list.place(9, Some(at(6.0)), &packed));
        assert_eq!((list.records[1].now[3], list.records[1].before[3]), (6.0, 5.0));
        list.pass_frame(2);
        assert_eq!(list.records[1].before[3], 6.0);
        list.place(9, None, &packed);
        assert_eq!(list.records[1].packed, 8);
        list.place(9, Some(at(20.0)), &packed);
        assert_eq!(
            (list.records[1].before[3], list.records[1].packed),
            (20.0, packed[1])
        );
    }
}
