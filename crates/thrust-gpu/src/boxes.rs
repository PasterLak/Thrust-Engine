use crate::accel::{BLAS, build_info, build_one, ranges};
use crate::accel::{BlasId, Refit};
use crate::{BufferId, Commands, Gpu};
use ash::vk;
use thrust_core::Result;

pub const BOX_BYTES: u64 = 24;
const QUICK: vk::BuildAccelerationStructureFlagsKHR =
    vk::BuildAccelerationStructureFlagsKHR::PREFER_FAST_BUILD;

impl Gpu {
    pub fn create_boxes(&mut self, boxes: BufferId, count: u32) -> Result<BlasId> {
        if !self.context.rays {
            return Ok(self.stand_ins(1)[0]);
        }
        let aabbs = vk::AccelerationStructureGeometryAabbsDataKHR::default()
            .data(vk::DeviceOrHostAddressConstKHR {
                device_address: self.address(boxes)?,
            })
            .stride(BOX_BYTES);
        let geometries = vec![
            vk::AccelerationStructureGeometryKHR::default()
                .geometry_type(vk::GeometryTypeKHR::AABBS)
                .geometry(vk::AccelerationStructureGeometryDataKHR { aabbs })
                .flags(vk::GeometryFlagsKHR::NO_DUPLICATE_ANY_HIT_INVOCATION),
        ];
        let (accel, scratch) = self.reserve(BLAS, QUICK, &geometries, &[count])?;
        let refit = Refit::new(geometries, ranges(&[count]), scratch);
        Ok(self.add_shape(accel, Some(refit)))
    }
}

impl Commands<'_> {
    pub fn build_boxes(&mut self, name: &'static str, id: BlasId, count: u32) {
        let gpu = &*self.gpu;
        let Some((accel, Some(refit))) = gpu.shape(id) else {
            return;
        };
        let limit = refit.ranges[0].primitive_count;
        let ranges = [refit.ranges[0].primitive_count(count.min(limit))];
        let info = build_info(BLAS, QUICK, &refit.geometries)
            .dst_acceleration_structure(accel.raw)
            .scratch_data(vk::DeviceOrHostAddressKHR {
                device_address: refit.scratch.address,
            });
        gpu.frames[gpu.frame].time(&gpu.context.device, self.raw, name, |raw| unsafe {
            build_one(&gpu.context.accel, raw, &info, &ranges);
        });
    }
}
