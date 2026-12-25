use crate::crowd::{Crowd, NEUTRAL_TINT};
use thrust_core::Result;
use thrust_core::bytemuck::{self, Pod, Zeroable};
use thrust_core::math::Affine3A;
use thrust_gpu::{BufferId, BufferKind, Gpu};

const COPIES: u32 = 2;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct GuideRecord {
    pub now: [f32; 12],
    pub before: [f32; 12],
    pub packed: u32,
    pub tint: [u8; 4],
    pub blas: u64,
}

#[derive(Default)]
pub(crate) struct GuideList {
    records: Vec<GuideRecord>,
    instances: Vec<u32>,
}

pub(crate) struct Guides {
    list: GuideList,
    packed: Vec<u32>,
    shapes: Vec<(u64, u32)>,
    buffers: [BufferId; COPIES as usize],
    stale: u32,
    used: usize,
}

impl GuideList {
    pub fn add(
        &mut self,
        instance: usize,
        transform: [f32; 12],
        [geometry, mask]: [u32; 2],
        blas: u64,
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

    pub fn reserve(&mut self, members: usize) -> usize {
        let first = self.records.len();
        self.records.resize(first + members, GuideRecord::zeroed());
        first
    }

    fn place(&mut self, instance: usize, transform: Option<Affine3A>, packed: &[u32]) -> bool {
        let Ok(slot) = self.instances.binary_search(&(instance as u32)) else {
            return false;
        };
        let record = &mut self.records[slot];
        match transform {
            None => record.packed &= 0x00ff_ffff,
            Some(transform) => {
                record.now = matrix_rows(&transform);
                if record.packed >> 24 == 0 {
                    record.before = record.now;
                }
                record.packed = packed[slot];
            }
        }
        true
    }

    fn pass_frame(&mut self, count: usize) {
        for record in &mut self.records[..count] {
            record.before = record.now;
        }
    }
}

impl Guides {
    pub fn new(gpu: &mut Gpu, list: GuideList, shapes: Vec<(u64, u32)>) -> Result<Self> {
        let size = (list.records.len().max(1) * size_of::<GuideRecord>()) as u64;
        Ok(Self {
            used: list.records.len() - list.instances.len(),
            packed: list.records[..list.instances.len()]
                .iter()
                .map(|record| record.packed)
                .collect(),
            shapes,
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

    pub fn crowd(&mut self) -> Crowd<'_> {
        self.stale = COPIES + 1;
        let first = self.list.instances.len();
        Crowd::new(&mut self.list.records[first..], &self.shapes, &mut self.used)
    }

    pub fn unused(&self) -> usize {
        self.list.records.len() - self.list.instances.len() - self.used
    }

    pub fn shape(&self, mesh: usize) -> Option<(u64, u32)> {
        self.shapes.get(mesh).copied()
    }

    pub fn upload(&mut self, gpu: &mut Gpu) -> Result<()> {
        if self.stale > 0 {
            self.stale -= 1;
            let buffer = self.buffers[gpu.frame_slot()];
            let count = self.list.instances.len() + self.used;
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
        list.add(4, matrix_rows(&at(1.0)), [7, 1], 0);
        list.add(9, matrix_rows(&at(5.0)), [8, 2], 0);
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
