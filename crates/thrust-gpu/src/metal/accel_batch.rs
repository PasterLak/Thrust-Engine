use crate::metal::RawShape;
use crate::metal::accel::{Plan, Shape};
use crate::metal::device::Gpu;
use crate::metal::images::Buffer;
use crate::types::{BlasGeometry, BlasId, BufferKind};
use objc2::rc::autoreleasepool;
use objc2::runtime::ProtocolObject;
use objc2_metal::{MTLAccelerationStructureCommandEncoder, MTLDevice};
use thrust_core::Result;
use thrust_core::bytemuck::cast_slice;

const STORAGE_BYTES: u64 = 128 << 20;
const SCRATCH_BYTES: u64 = 32 << 20;
const SCRATCH_ALIGNMENT: u64 = 256;

struct Job {
    plan: Plan,
    storage: u64,
    scratch: u64,
}

impl Gpu {
    pub fn create_blas_batch(&mut self, meshes: &[Vec<BlasGeometry>]) -> Result<Vec<BlasId>> {
        let first = self.accels.len() as u32;
        let jobs = meshes
            .iter()
            .map(|parts| self.measure(parts))
            .collect::<Result<Vec<_>>>()?;
        if jobs.is_empty() {
            return Ok(Vec::new());
        }
        let total: u64 = jobs.iter().map(|job| job.scratch).sum();
        let largest = jobs.iter().map(|job| job.scratch).max().unwrap_or(0);
        let scratch = self.allocate(total.min(SCRATCH_BYTES).max(largest), BufferKind::Device)?;
        let sizes = self.allocate(jobs.len() as u64 * 4, BufferKind::Readback)?;
        let mut rest = &jobs[..];
        while !rest.is_empty() {
            let (group, later) = rest.split_at(fitting(rest.iter().map(|job| job.storage), STORAGE_BYTES));
            autoreleasepool(|_| self.build_group(group, &scratch, &sizes))?;
            rest = later;
        }
        self.discard(scratch);
        self.discard(sizes);
        Ok((first..self.accels.len() as u32).map(BlasId).collect())
    }

    fn measure(&self, parts: &[BlasGeometry]) -> Result<Job> {
        let plan = self.plan(parts)?;
        let sizes = self.device.accelerationStructureSizesWithDescriptor(&plan);
        Ok(Job {
            plan,
            storage: sizes.accelerationStructureSize as u64,
            scratch: (sizes.buildScratchBufferSize as u64).next_multiple_of(SCRATCH_ALIGNMENT),
        })
    }

    fn build_group(&mut self, jobs: &[Job], scratch: &Buffer, sizes: &Buffer) -> Result<()> {
        let built = jobs
            .iter()
            .map(|job| self.allocate_shape(job.storage as usize))
            .collect::<Result<Vec<_>>>()?;
        self.submit_once(|record| {
            let mut used = 0;
            for (job, raw) in jobs.iter().zip(&built) {
                if used + job.scratch > scratch.size {
                    record.end();
                    used = 0;
                }
                record
                    .build()?
                    .buildAccelerationStructure_descriptor_scratchBuffer_scratchBufferOffset(
                        raw,
                        &job.plan,
                        &scratch.raw,
                        used as usize,
                    );
                used += job.scratch;
            }
            record.end();
            let encoder = record.build()?;
            for (index, raw) in built.iter().enumerate() {
                encoder.writeCompactedAccelerationStructureSize_toBuffer_offset(raw, &sizes.raw, index * 4);
            }
            Ok(())
        })?;
        let bytes = unsafe { std::slice::from_raw_parts(sizes.mapped, jobs.len() * 4) };
        let compact = cast_slice::<u8, u32>(bytes)
            .iter()
            .map(|size| self.allocate_shape(*size as usize))
            .collect::<Result<Vec<RawShape>>>()?;
        self.submit_once(|record| {
            let encoder = record.build()?;
            for (source, target) in built.iter().zip(&compact) {
                encoder.copyAndCompactAccelerationStructure_toAccelerationStructure(source, target);
            }
            Ok(())
        })?;
        for raw in &built {
            self.residency.remove(ProtocolObject::from_ref(&**raw));
        }
        for raw in compact {
            self.add_shape(Shape { raw, refit: None });
        }
        Ok(())
    }
}

fn fitting(sizes: impl Iterator<Item = u64>, limit: u64) -> usize {
    let mut used = 0;
    let count = sizes
        .take_while(|size| {
            used += size;
            used <= limit
        })
        .count();
    count.max(1)
}

#[cfg(test)]
mod tests {
    use super::fitting;

    #[test]
    fn a_group_stays_under_the_limit_and_is_never_empty() {
        assert_eq!(fitting([40, 50, 30].into_iter(), 100), 2);
        assert_eq!(fitting([200, 10].into_iter(), 100), 1);
    }
}
