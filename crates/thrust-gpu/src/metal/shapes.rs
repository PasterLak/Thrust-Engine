use crate::metal::accel::{Plan, handle};
use crate::metal::commands::Commands;
use crate::metal::device::Gpu;
use crate::metal::{RawShape, missing};
use crate::pool::{Build, Patch};
use crate::types::{BlasGeometry, BufferId, ShapeNeeds};
use objc2::runtime::ProtocolObject;
use objc2_metal::{MTLAccelerationStructureCommandEncoder, MTLBlitCommandEncoder, MTLDevice, MTLHeap};
use thrust_core::Result;

const SCRATCH_ALIGNMENT: u64 = 256;

pub(crate) type Structure = RawShape;

pub(crate) struct ShapePlan(Plan);

impl Gpu {
    pub(crate) fn set_owner(&mut self, _: u32) {}

    pub(crate) fn release_owner(&mut self, _: u32) {}

    pub(crate) fn scratch_alignment(&self) -> u64 {
        SCRATCH_ALIGNMENT
    }

    pub(crate) fn scratch_start(&self, _: BufferId) -> Result<u64> {
        Ok(0)
    }

    pub(crate) fn plan_shape(&self, parts: &[BlasGeometry]) -> Result<ShapePlan> {
        self.plan(parts).map(ShapePlan)
    }

    pub(crate) fn shape_needs(&self, plan: &ShapePlan) -> ShapeNeeds {
        let sizes = self.device.accelerationStructureSizesWithDescriptor(&plan.0);
        let place = unsafe {
            self.device
                .heapAccelerationStructureSizeAndAlignWithSize(sizes.accelerationStructureSize)
        };
        ShapeNeeds {
            storage: place.size as u64,
            alignment: place.align as u64,
            scratch: sizes.buildScratchBufferSize as u64,
        }
    }

    pub(crate) fn create_structure_at(
        &self,
        storage: BufferId,
        offset: u64,
        size: u64,
    ) -> Result<(Structure, u64)> {
        let raw = match &self.buffer(storage)?.storage {
            Some(heap) => unsafe {
                heap.newAccelerationStructureWithSize_offset(size as usize, offset as usize)
            },
            None => self.device.newAccelerationStructureWithSize(size as usize),
        }
        .ok_or_else(missing("a pooled acceleration structure"))?;
        if !self.heaps_hold_shapes {
            self.residency.add(ProtocolObject::from_ref(&*raw));
        }
        let address = handle(&raw);
        Ok((raw, address))
    }

    pub(crate) fn destroy_structure(&self, raw: Structure) {
        if !self.heaps_hold_shapes {
            self.residency.remove(ProtocolObject::from_ref(&*raw));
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
        let encoder = self.record.blit()?;
        self.start(name);
        let source = &self.gpu.buffer(source)?.raw;
        for patch in patches {
            let Ok(target) = self.gpu.buffer(patch.target) else {
                continue;
            };
            unsafe {
                encoder.copyFromBuffer_sourceOffset_toBuffer_destinationOffset_size(
                    source,
                    patch.source as usize,
                    &target.raw,
                    patch.offset as usize,
                    patch.size as usize,
                );
            }
        }
        self.stop();
        Ok(())
    }

    pub(crate) fn build_shapes(
        &mut self,
        name: &'static str,
        scratch: BufferId,
        builds: &[Build],
    ) -> Result<()> {
        let encoder = self.record.build()?;
        self.start(name);
        let scratch = &self.gpu.buffer(scratch)?.raw;
        for build in builds {
            encoder.buildAccelerationStructure_descriptor_scratchBuffer_scratchBufferOffset(
                &build.raw,
                &build.plan.0,
                scratch,
                build.scratch as usize,
            );
        }
        self.stop();
        Ok(())
    }
}
