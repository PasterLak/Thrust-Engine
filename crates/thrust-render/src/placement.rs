use crate::loading::InstanceRecord;
use thrust_core::Result;
use thrust_core::bytemuck;
use thrust_core::math::Affine3A;
use thrust_gpu::{BufferId, BufferKind, Commands, Gpu};

use crate::guides::matrix_rows;

const PATCHES: usize = 2048;

pub(crate) struct Placement {
    pub(crate) records: Vec<InstanceRecord>,
    waiting: Vec<u32>,
    marked: Vec<bool>,
    batch: Vec<InstanceRecord>,
    sent: usize,
    staging: Option<[BufferId; 2]>,
}

impl Placement {
    pub fn new(records: Vec<InstanceRecord>) -> Self {
        Self {
            marked: vec![false; records.len()],
            waiting: Vec::with_capacity(records.len()),
            batch: Vec::with_capacity(PATCHES),
            records,
            sent: 0,
            staging: None,
        }
    }

    fn mark(&mut self, index: usize) {
        if !std::mem::replace(&mut self.marked[index], true) {
            self.waiting.push(index as u32);
        }
    }

    pub fn tint(&mut self, index: usize, tint: [u8; 4]) {
        let Some(record) = self.records.get_mut(index) else {
            return;
        };
        if record.tint != tint {
            record.tint = tint;
            self.mark(index);
        }
    }

    pub fn hide(&mut self, index: usize) {
        if let Some(record) = self.records.get_mut(index) {
            record.packed &= 0x00ff_ffff;
            self.mark(index);
        }
    }

    pub fn replace(
        &mut self,
        index: usize,
        (blas, geometry): (u64, u32),
        transform: &Affine3A,
        tint: [u8; 4],
    ) {
        let Some(record) = self.records.get_mut(index) else {
            return;
        };
        let rows = matrix_rows(transform);
        if (record.blas, record.packed & 0x00ff_ffff) != (blas, geometry) {
            record.kind = 0;
            record.motion = [0.0; 4];
        }
        record.transform = rows;
        record.blas = blas;
        record.packed = geometry | 1 << 24;
        record.tint = tint;
        self.mark(index);
    }

    fn collect(&mut self) {
        self.sent = self.waiting.len().min(PATCHES);
        self.batch.clear();
        for index in &self.waiting[..self.sent] {
            self.batch.push(self.records[*index as usize]);
            self.marked[*index as usize] = false;
        }
    }

    pub fn upload(&mut self, gpu: &mut Gpu) -> Result<()> {
        self.collect();
        if self.sent == 0 {
            return Ok(());
        }
        let staging = match self.staging {
            Some(staging) => staging,
            None => {
                let size = (PATCHES * size_of::<InstanceRecord>()) as u64;
                *self.staging.insert([
                    gpu.create_buffer(size, BufferKind::Upload)?,
                    gpu.create_buffer(size, BufferKind::Upload)?,
                ])
            }
        };
        gpu.write(staging[gpu.frame_slot()], 0, bytemuck::cast_slice(&self.batch))
    }

    pub fn record(&mut self, commands: &mut Commands<'_>, target: BufferId) -> Result<()> {
        if let Some(staging) = self.staging.filter(|_| self.sent > 0) {
            let source = staging[commands.frame_slot()];
            let size = size_of::<InstanceRecord>() as u64;
            commands.patch_buffer(source, target, size, &self.waiting[..self.sent])?;
        }
        self.waiting.drain(..self.sent);
        self.sent = 0;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_core::bytemuck::Zeroable;
    use thrust_core::math::Vec3;

    #[test]
    fn changes_wait_for_a_batch_and_are_sent_once() {
        let mut placement = Placement::new(vec![InstanceRecord::zeroed(); PATCHES + 10]);
        for index in 0..PATCHES + 10 {
            placement.tint(index, [1, 2, 3, 4]);
            placement.tint(index, [1, 2, 3, 5]);
        }
        placement.collect();
        assert_eq!((placement.sent, placement.waiting.len()), (PATCHES, PATCHES + 10));
        assert_eq!(placement.batch[7].tint, [1, 2, 3, 5]);
        placement.waiting.drain(..placement.sent);
        placement.collect();
        assert_eq!(placement.sent, 10);
    }

    #[test]
    fn another_mesh_ends_the_motion_and_shows_a_hidden_instance() {
        let mut record = InstanceRecord::zeroed();
        (record.kind, record.packed, record.blas) = (1, 5 | 1 << 24, 40);
        let mut placement = Placement::new(vec![record]);
        placement.hide(0);
        assert_eq!(placement.records[0].packed, 5);
        placement.replace(0, (40, 5), &Affine3A::from_translation(Vec3::X), [9; 4]);
        assert_eq!(
            (placement.records[0].kind, placement.records[0].packed),
            (1, 5 | 1 << 24)
        );
        placement.replace(0, (80, 6), &Affine3A::IDENTITY, [9; 4]);
        assert_eq!((placement.records[0].kind, placement.records[0].blas), (0, 80));
    }
}
