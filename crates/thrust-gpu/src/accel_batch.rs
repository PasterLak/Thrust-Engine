use crate::accel::{Accel, BLAS, BlasGeometry, BlasId, TRACED, build_info, create_structure, ranges};
use crate::device::Gpu;
use crate::failed;
use crate::resources::{Buffer, BufferKind};
use ash::vk;
use thrust_core::Result;

const STORAGE_BYTES: u64 = 128 << 20;
const SCRATCH_BYTES: u64 = 32 << 20;
const STORAGE_ALIGNMENT: u64 = 256;

struct Job {
    geometries: Vec<vk::AccelerationStructureGeometryKHR<'static>>,
    counts: Vec<u32>,
    storage: u64,
    scratch: u64,
}

struct Arena {
    storage: Buffer,
    scratch: Buffer,
    queries: vk::QueryPool,
}

fn flags() -> vk::BuildAccelerationStructureFlagsKHR {
    TRACED | vk::BuildAccelerationStructureFlagsKHR::ALLOW_COMPACTION
}

fn group_end(jobs: &[Job], start: usize, limit: u64) -> usize {
    let mut used = 0;
    let fitting = jobs[start..].iter().take_while(|job| {
        used += job.storage;
        used <= limit
    });
    start + fitting.count().max(1)
}

impl Gpu {
    pub fn create_blas_batch(&mut self, meshes: &[Vec<BlasGeometry>]) -> Result<Vec<BlasId>> {
        if !self.context.rays {
            return Ok(self.stand_ins(meshes.len()));
        }
        let first = self.accels.len() as u32;
        let alignment = self.context.scratch_alignment.max(STORAGE_ALIGNMENT);
        let jobs = meshes
            .iter()
            .map(|parts| self.measure(parts, alignment))
            .collect::<Result<Vec<_>>>()?;
        if jobs.is_empty() {
            return Ok(Vec::new());
        }
        let size = |need: fn(&Job) -> u64, limit: u64| {
            let total: u64 = jobs.iter().map(need).sum();
            let largest = jobs.iter().map(need).max().unwrap_or(0);
            total.min(limit).max(largest)
        };
        let (storage, scratch) = (
            size(|job| job.storage, STORAGE_BYTES),
            size(|job| job.scratch, SCRATCH_BYTES),
        );
        let info = vk::QueryPoolCreateInfo::default()
            .query_type(vk::QueryType::ACCELERATION_STRUCTURE_COMPACTED_SIZE_KHR)
            .query_count(jobs.len() as u32);
        let (context, memory) = (&self.context, &mut self.memory);
        let arena = Arena {
            storage: Buffer::transient(context, memory, storage, BufferKind::AccelStorage)?,
            scratch: Buffer::transient(context, memory, scratch, BufferKind::Device)?,
            queries: unsafe { context.device.create_query_pool(&info, None) }
                .map_err(failed("create query pool"))?,
        };
        let built = self.build_groups(&jobs, &arena);
        unsafe { self.context.device.destroy_query_pool(arena.queries, None) };
        arena.storage.destroy(&self.context, &mut self.memory);
        arena.scratch.destroy(&self.context, &mut self.memory);
        built?;
        Ok((first..self.accels.len() as u32).map(BlasId).collect())
    }

    fn build_groups(&mut self, jobs: &[Job], arena: &Arena) -> Result<()> {
        let mut start = 0;
        while start < jobs.len() {
            let end = group_end(jobs, start, arena.storage.size);
            let mut raws = Vec::with_capacity(end - start);
            let built = self.build_group(&jobs[start..end], arena, &mut raws);
            for raw in raws {
                unsafe { self.context.accel.destroy_acceleration_structure(raw, None) };
            }
            built?;
            start = end;
        }
        Ok(())
    }

    fn measure(&self, parts: &[BlasGeometry], alignment: u64) -> Result<Job> {
        let (geometries, counts) = self.triangles(parts)?;
        let mut sizes = vk::AccelerationStructureBuildSizesInfoKHR::default();
        unsafe {
            self.context.accel.get_acceleration_structure_build_sizes(
                vk::AccelerationStructureBuildTypeKHR::DEVICE,
                &build_info(BLAS, flags(), &geometries),
                &counts,
                &mut sizes,
            );
        }
        Ok(Job {
            geometries,
            counts,
            storage: sizes
                .acceleration_structure_size
                .next_multiple_of(STORAGE_ALIGNMENT),
            scratch: sizes.build_scratch_size.next_multiple_of(alignment),
        })
    }

    fn build_group(
        &mut self,
        jobs: &[Job],
        arena: &Arena,
        raws: &mut Vec<vk::AccelerationStructureKHR>,
    ) -> Result<()> {
        let mut offset = 0;
        for job in jobs {
            let size = job.storage;
            raws.push(create_structure(
                &self.context,
                arena.storage.raw,
                offset,
                size,
                BLAS,
            )?);
            offset += size;
        }
        let count = jobs.len() as u32;
        unsafe { self.context.device.reset_query_pool(arena.queries, 0, count) };
        self.submit_once(|device, commands| self.record_builds(device, commands, jobs, raws, arena))?;
        let mut sizes = vec![0u64; jobs.len()];
        let wait = vk::QueryResultFlags::TYPE_64 | vk::QueryResultFlags::WAIT;
        unsafe {
            self.context
                .device
                .get_query_pool_results(arena.queries, 0, &mut sizes, wait)
        }
        .map_err(failed("read compacted size"))?;
        let mut compact = Vec::with_capacity(sizes.len());
        for size in sizes {
            let accel = Accel::new(&self.context, &mut self.memory, BLAS, size)?;
            compact.push(accel.raw);
            self.add_shape(accel, None);
        }
        self.submit_once(|_, commands| {
            for (source, target) in raws.iter().zip(&compact) {
                let copy = vk::CopyAccelerationStructureInfoKHR::default()
                    .src(*source)
                    .dst(*target)
                    .mode(vk::CopyAccelerationStructureModeKHR::COMPACT);
                unsafe {
                    self.context
                        .accel
                        .cmd_copy_acceleration_structure(commands, &copy);
                }
            }
        })
    }

    fn record_builds(
        &self,
        device: &ash::Device,
        commands: vk::CommandBuffer,
        jobs: &[Job],
        raws: &[vk::AccelerationStructureKHR],
        arena: &Arena,
    ) {
        let barrier = || {
            let stage = vk::PipelineStageFlags2::ACCELERATION_STRUCTURE_BUILD_KHR;
            let write = vk::AccessFlags2::ACCELERATION_STRUCTURE_WRITE_KHR;
            let barrier = [vk::MemoryBarrier2::default()
                .src_stage_mask(stage)
                .src_access_mask(write)
                .dst_stage_mask(stage)
                .dst_access_mask(write | vk::AccessFlags2::ACCELERATION_STRUCTURE_READ_KHR)];
            let info = vk::DependencyInfo::default().memory_barriers(&barrier);
            unsafe { device.cmd_pipeline_barrier2(commands, &info) };
        };
        let mut used = 0;
        for (job, raw) in jobs.iter().zip(raws) {
            if used + job.scratch > arena.scratch.size {
                barrier();
                used = 0;
            }
            let info = build_info(BLAS, flags(), &job.geometries)
                .dst_acceleration_structure(*raw)
                .scratch_data(vk::DeviceOrHostAddressKHR {
                    device_address: arena.scratch.address + used,
                });
            used += job.scratch;
            let ranges = ranges(&job.counts);
            unsafe {
                self.context
                    .accel
                    .cmd_build_acceleration_structures(commands, &[info], &[&ranges]);
            }
        }
        barrier();
        unsafe {
            self.context.accel.cmd_write_acceleration_structures_properties(
                commands,
                raws,
                vk::QueryType::ACCELERATION_STRUCTURE_COMPACTED_SIZE_KHR,
                arena.queries,
                0,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_stay_under_the_limit_and_always_advance() {
        let jobs = [40, 50, 30, 200, 10].map(|storage| Job {
            geometries: Vec::new(),
            counts: Vec::new(),
            storage,
            scratch: 0,
        });
        let mut start = 0;
        let mut ends = Vec::new();
        while start < jobs.len() {
            start = group_end(&jobs, start, 100);
            ends.push(start);
        }
        assert_eq!(ends, [2, 3, 4, 5]);
    }
}
