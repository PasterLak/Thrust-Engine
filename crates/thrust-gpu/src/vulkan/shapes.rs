use crate::pool::{Build, Patch};
use crate::types::{BlasGeometry, BlasId, BufferId, ImageId, ShapeNeeds};
use crate::vulkan::accel::{BLAS, TRACED, build_info, create_structure, ranges};
use crate::vulkan::commands::Commands;
use crate::vulkan::device::Gpu;
use crate::vulkan::resources::Image;
use ash::vk;
use thrust_core::Result;

const SHAPE_ALIGNMENT: u64 = 256;

#[derive(Clone)]
pub(crate) struct Structure(vk::AccelerationStructureKHR);

pub(crate) struct ShapePlan {
    geometries: Vec<vk::AccelerationStructureGeometryKHR<'static>>,
    counts: Vec<u32>,
}

impl Gpu {
    pub(crate) fn set_owner(&mut self, owner: u32) {
        self.memory.owner = owner;
    }

    pub(crate) fn release_owner(&mut self, owner: u32) {
        self.memory.release_owner(&self.context, owner);
    }

    pub(crate) fn drop_scene(&mut self) {
        if let Some((accel, rebuild)) = self.tlas.take() {
            accel.destroy(&self.context, &mut self.memory);
            rebuild.destroy(&self.context, &mut self.memory);
        }
    }

    pub(crate) fn drop_shape(&mut self, id: BlasId) {
        if let Some((accel, refit)) = self.accels[id.0 as usize].take() {
            accel.destroy(&self.context, &mut self.memory);
            if let Some(refit) = refit {
                refit.destroy(&self.context, &mut self.memory);
            }
        }
    }

    pub(crate) fn drop_buffer(&mut self, id: BufferId) {
        if let Some(buffer) = self.buffers[id.0 as usize].take() {
            buffer.destroy(&self.context, &mut self.memory);
        }
    }

    pub(crate) fn drop_image(&mut self, id: ImageId) {
        let vacant = Image::vacant(self.images[id.0 as usize].desc);
        std::mem::replace(&mut self.images[id.0 as usize], vacant).destroy(&self.context);
        self.stream.free_slot(id);
    }

    pub(crate) fn scratch_alignment(&self) -> u64 {
        self.context.scratch_alignment.max(SHAPE_ALIGNMENT)
    }

    pub(crate) fn scratch_start(&self, scratch: BufferId) -> Result<u64> {
        let address = self.address(scratch)?;
        Ok(address.next_multiple_of(self.scratch_alignment()) - address)
    }

    pub(crate) fn plan_shape(&self, parts: &[BlasGeometry]) -> Result<ShapePlan> {
        let (geometries, counts) = self.triangles(parts)?;
        Ok(ShapePlan { geometries, counts })
    }

    pub(crate) fn shape_needs(&self, plan: &ShapePlan) -> ShapeNeeds {
        let mut sizes = vk::AccelerationStructureBuildSizesInfoKHR::default();
        unsafe {
            self.context.accel.get_acceleration_structure_build_sizes(
                vk::AccelerationStructureBuildTypeKHR::DEVICE,
                &build_info(BLAS, TRACED, &plan.geometries),
                &plan.counts,
                &mut sizes,
            );
        }
        ShapeNeeds {
            storage: sizes.acceleration_structure_size,
            alignment: SHAPE_ALIGNMENT,
            scratch: sizes.build_scratch_size,
        }
    }

    pub(crate) fn create_structure_at(
        &self,
        storage: BufferId,
        offset: u64,
        size: u64,
    ) -> Result<(Structure, u64)> {
        let storage = self.buffer(storage)?.raw;
        let raw = create_structure(&self.context, storage, offset, size, BLAS)?;
        let info = vk::AccelerationStructureDeviceAddressInfoKHR::default().acceleration_structure(raw);
        let address = unsafe {
            self.context
                .accel
                .get_acceleration_structure_device_address(&info)
        };
        Ok((Structure(raw), address))
    }

    pub(crate) fn destroy_structure(&self, structure: Structure) {
        unsafe {
            self.context
                .accel
                .destroy_acceleration_structure(structure.0, None);
        }
    }
}

impl Commands<'_> {
    pub(crate) fn copy_patches(
        &mut self,
        name: &'static str,
        source: BufferId,
        patches: &[Patch],
    ) -> Result<()> {
        let source = self.gpu.buffer(source)?.raw;
        self.timed(name, |device, raw| {
            for patch in patches {
                let Ok(target) = self.gpu.buffer(patch.target) else {
                    continue;
                };
                let copy = [vk::BufferCopy::default()
                    .src_offset(patch.source)
                    .dst_offset(patch.offset)
                    .size(patch.size)];
                unsafe { device.cmd_copy_buffer(raw, source, target.raw, &copy) };
            }
        });
        Ok(())
    }

    pub(crate) fn build_shapes(
        &mut self,
        name: &'static str,
        scratch: BufferId,
        builds: &[Build],
    ) -> Result<()> {
        let scratch = self.gpu.address(scratch)?;
        self.timed(name, |_, raw| {
            for build in builds {
                let info = build_info(BLAS, TRACED, &build.plan.geometries)
                    .dst_acceleration_structure(build.raw.0)
                    .scratch_data(vk::DeviceOrHostAddressKHR {
                        device_address: scratch + build.scratch,
                    });
                let ranges = ranges(&build.plan.counts);
                unsafe {
                    self.gpu
                        .context
                        .accel
                        .cmd_build_acceleration_structures(raw, &[info], &[&ranges]);
                }
            }
        });
        Ok(())
    }
}
