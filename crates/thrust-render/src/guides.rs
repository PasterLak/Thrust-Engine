use thrust_core::Result;
use thrust_core::bytemuck::{self, Pod, Zeroable};
use thrust_core::math::Affine3A;
use thrust_gpu::{BufferId, BufferKind, Gpu};

const COPIES: u32 = 2;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct GuideRecord {
    now: [f32; 12],
    before: [f32; 12],
    mask: u32,
    padding: [u32; 3],
}

impl GuideRecord {
    fn place(&mut self, transform: Option<Affine3A>, mask: u32) {
        let Some(transform) = transform else {
            self.mask = 0;
            return;
        };
        self.now = matrix_rows(&transform);
        if self.mask == 0 {
            self.before = self.now;
        }
        self.mask = mask;
    }
}

#[derive(Default)]
pub(crate) struct GuideList {
    records: Vec<GuideRecord>,
    instances: Vec<u32>,
}

pub(crate) struct Guides {
    list: GuideList,
    masks: Vec<u32>,
    spawned: usize,
    buffers: [BufferId; COPIES as usize],
    stale: u32,
}

impl GuideList {
    pub fn add(&mut self, instance: usize, transform: [f32; 12], mask: u32) -> usize {
        self.instances.push(instance as u32);
        self.records.push(GuideRecord {
            now: transform,
            before: transform,
            mask,
            padding: [0; 3],
        });
        self.records.len() - 1
    }

    fn place(&mut self, instance: usize, transform: Option<Affine3A>, masks: &[u32]) -> bool {
        let Ok(slot) = self.instances.binary_search(&(instance as u32)) else {
            return false;
        };
        self.records[slot].place(transform, masks[slot]);
        true
    }

    pub fn reserve(&mut self, count: usize) -> usize {
        let first = self.records.len();
        self.records.resize(first + count, GuideRecord::zeroed());
        first
    }

    fn pass_frame(&mut self) {
        for record in &mut self.records {
            record.before = record.now;
        }
    }
}

impl Guides {
    pub fn new(gpu: &mut Gpu, mut list: GuideList, room: usize) -> Result<Self> {
        let spawned = list.reserve(room);
        let size = (list.records.len().max(1) * size_of::<GuideRecord>()) as u64;
        Ok(Self {
            spawned,
            masks: list.records.iter().map(|record| record.mask).collect(),
            list,
            buffers: [
                gpu.create_buffer(size, BufferKind::Upload)?,
                gpu.create_buffer(size, BufferKind::Upload)?,
            ],
            stale: COPIES,
        })
    }

    pub fn place(&mut self, instance: usize, transform: Option<Affine3A>) {
        if self.list.place(instance, transform, &self.masks) {
            self.stale = COPIES + 1;
        }
    }

    pub fn spawned(&self) -> usize {
        self.spawned
    }

    pub fn spawn(&mut self, slot: usize, transform: Affine3A, mask: u32) {
        let now = matrix_rows(&transform);
        self.masks[self.spawned + slot] = mask;
        self.list.records[self.spawned + slot] = GuideRecord {
            now,
            before: now,
            mask,
            padding: [0; 3],
        };
        self.stale = COPIES + 1;
    }

    pub fn place_spawned(&mut self, slot: usize, transform: Option<Affine3A>) {
        let index = self.spawned + slot;
        self.list.records[index].place(transform, self.masks[index]);
        self.stale = COPIES + 1;
    }

    pub fn upload(&mut self, gpu: &mut Gpu) -> Result<()> {
        if self.stale > 0 {
            self.stale -= 1;
            let buffer = self.buffers[gpu.frame_slot()];
            gpu.write(buffer, 0, bytemuck::cast_slice(&self.list.records))?;
            self.list.pass_frame();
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
        list.add(4, matrix_rows(&at(1.0)), 1);
        list.add(9, matrix_rows(&at(5.0)), 2);
        let masks = [1, 2];
        assert!(!list.place(5, Some(at(0.0)), &masks));
        assert!(list.place(9, Some(at(6.0)), &masks));
        assert_eq!((list.records[1].now[3], list.records[1].before[3]), (6.0, 5.0));
        list.pass_frame();
        assert_eq!(list.records[1].before[3], 6.0);
        list.place(9, None, &masks);
        assert_eq!(list.records[1].mask, 0);
        list.place(9, Some(at(20.0)), &masks);
        assert_eq!((list.records[1].before[3], list.records[1].mask), (20.0, 2));
    }
}
