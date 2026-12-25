use crate::metal::commands::Commands;
use crate::metal::device::Gpu;
use crate::metal::images::{Buffer, extent};
use crate::metal::pipeline::Computing;
use crate::metal::recorder::Recorder;
use crate::metal::{RawBuffer, RawShape, missing};
use crate::types::{BlasGeometry, BlasId, BufferId, BufferKind};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSArray;
use objc2_metal::{
    MTLAccelerationStructure, MTLAccelerationStructureCommandEncoder,
    MTLAccelerationStructureGeometryDescriptor, MTLAccelerationStructureInstanceDescriptorType,
    MTLAccelerationStructureTriangleGeometryDescriptor, MTLAccelerationStructureUsage, MTLAttributeFormat,
    MTLBuffer, MTLComputeCommandEncoder, MTLDevice, MTLIndexType,
    MTLIndirectAccelerationStructureInstanceDescriptor, MTLInstanceAccelerationStructureDescriptor,
    MTLPrimitiveAccelerationStructureDescriptor, MTLResourceID,
};
use std::ptr::NonNull;
use thrust_core::Result;
use thrust_core::bytemuck::cast_slice;

const RECORD_BYTES: usize = size_of::<MTLIndirectAccelerationStructureInstanceDescriptor>();
const SOURCE_SLOT: usize = 0;
const TARGET_SLOT: usize = 1;
const JOB_SLOT: usize = 3;

pub(crate) type Plan = Retained<MTLPrimitiveAccelerationStructureDescriptor>;

pub(crate) struct Shape {
    pub raw: RawShape,
    pub refit: Option<(Plan, Buffer)>,
}

pub(crate) struct Scene {
    raw: RawShape,
    plan: Retained<MTLInstanceAccelerationStructureDescriptor>,
    scratch: Buffer,
    records: Buffer,
    source: RawBuffer,
    limit: u32,
}

pub(crate) fn handle(raw: &RawShape) -> u64 {
    let id: MTLResourceID = raw.gpuResourceID();
    unsafe { std::mem::transmute::<MTLResourceID, u64>(id) }
}

impl Gpu {
    pub(crate) fn plan(&self, parts: &[BlasGeometry]) -> Result<Plan> {
        let mut geometries = Vec::with_capacity(parts.len());
        for part in parts {
            let info = MTLAccelerationStructureTriangleGeometryDescriptor::new();
            info.setVertexBuffer(Some(&self.buffer(part.vertices)?.raw));
            info.setIndexBuffer(Some(&self.buffer(part.indices)?.raw));
            info.setVertexFormat(MTLAttributeFormat::Float3);
            info.setIndexType(MTLIndexType::UInt32);
            unsafe {
                info.setVertexBufferOffset(part.vertex_offset as usize);
                info.setVertexStride(part.vertex_stride as usize);
                info.setIndexBufferOffset(part.index_offset as usize);
                info.setTriangleCount(part.index_count as usize / 3);
            }
            info.setOpaque(part.opaque);
            info.setAllowDuplicateIntersectionFunctionInvocation(false);
            geometries.push(Retained::into_super(info));
        }
        let geometries: Retained<NSArray<MTLAccelerationStructureGeometryDescriptor>> =
            NSArray::from_retained_slice(&geometries);
        let plan = MTLPrimitiveAccelerationStructureDescriptor::descriptor();
        plan.setGeometryDescriptors(Some(&geometries));
        Ok(plan)
    }

    pub(crate) fn allocate_shape(&self, size: usize) -> Result<RawShape> {
        let raw = self
            .device
            .newAccelerationStructureWithSize(size)
            .ok_or_else(missing("an acceleration structure"))?;
        self.residency.add(ProtocolObject::from_ref(&*raw));
        Ok(raw)
    }

    pub(crate) fn discard_shape(&self, shape: Shape) {
        self.residency.remove(ProtocolObject::from_ref(&*shape.raw));
        if let Some((_, scratch)) = shape.refit {
            self.discard(scratch);
        }
    }

    pub(crate) fn create_dynamic(&self, parts: &[BlasGeometry]) -> Result<Shape> {
        let plan = self.plan(parts)?;
        plan.setUsage(MTLAccelerationStructureUsage::Refit);
        let sizes = self.device.accelerationStructureSizesWithDescriptor(&plan);
        let raw = self.allocate_shape(sizes.accelerationStructureSize)?;
        let scratch = sizes.buildScratchBufferSize.max(sizes.refitScratchBufferSize);
        let scratch = self.allocate(scratch as u64, BufferKind::Device)?;
        self.submit_once(|record| {
            record
                .build()?
                .buildAccelerationStructure_descriptor_scratchBuffer_scratchBufferOffset(
                    &raw,
                    &plan,
                    &scratch.raw,
                    0,
                );
            Ok(())
        })?;
        Ok(Shape {
            raw,
            refit: Some((plan, scratch)),
        })
    }

    pub fn create_dynamic_blas(&mut self, parts: &[BlasGeometry]) -> Result<BlasId> {
        let shape = self.create_dynamic(parts)?;
        Ok(self.add_shape(shape))
    }

    pub(crate) fn add_shape(&mut self, shape: Shape) -> BlasId {
        self.accels.push(Some(shape));
        let id = BlasId(self.accels.len() as u32 - 1);
        self.scopes.note_shape(id);
        id
    }

    fn shape(&self, id: BlasId) -> Option<&Shape> {
        self.accels.get(id.0 as usize)?.as_ref()
    }

    pub fn blas_address(&self, id: BlasId) -> u64 {
        self.shape(id).map_or(0, |shape| handle(&shape.raw))
    }

    fn create_spare(&self) -> Result<Shape> {
        let corners = [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let vertices = self.device_buffer(cast_slice(&corners))?;
        let indices = self.device_buffer(cast_slice(&[0u32, 1, 2]))?;
        let info = MTLAccelerationStructureTriangleGeometryDescriptor::new();
        info.setVertexBuffer(Some(&vertices.raw));
        info.setIndexBuffer(Some(&indices.raw));
        info.setVertexFormat(MTLAttributeFormat::Float3);
        info.setIndexType(MTLIndexType::UInt32);
        info.setVertexStride(12);
        info.setTriangleCount(1);
        let plan = MTLPrimitiveAccelerationStructureDescriptor::descriptor();
        plan.setGeometryDescriptors(Some(&NSArray::from_retained_slice(&[Retained::into_super(info)])));
        let sizes = self.device.accelerationStructureSizesWithDescriptor(&plan);
        let raw = self.allocate_shape(sizes.accelerationStructureSize)?;
        let scratch = self.allocate(sizes.buildScratchBufferSize as u64, BufferKind::Device)?;
        self.submit_once(|record| {
            record
                .build()?
                .buildAccelerationStructure_descriptor_scratchBuffer_scratchBufferOffset(
                    &raw,
                    &plan,
                    &scratch.raw,
                    0,
                );
            Ok(())
        })?;
        for buffer in [vertices, indices, scratch] {
            self.discard(buffer);
        }
        Ok(Shape { raw, refit: None })
    }

    pub fn create_tlas(&mut self, instances: BufferId, count: u32) -> Result<()> {
        self.wait_idle()?;
        if self.spare.is_none() {
            self.spare = Some(self.create_spare()?);
        }
        let source = self.buffer(instances)?.raw.clone();
        let limit = count.max(1);
        let records = self.allocate(limit as u64 * RECORD_BYTES as u64, BufferKind::Device)?;
        let plan = MTLInstanceAccelerationStructureDescriptor::descriptor();
        plan.setInstanceDescriptorBuffer(Some(&records.raw));
        plan.setInstanceDescriptorType(MTLAccelerationStructureInstanceDescriptorType::Indirect);
        unsafe { plan.setInstanceDescriptorStride(RECORD_BYTES) };
        plan.setInstanceCount(limit as usize);
        let sizes = self.device.accelerationStructureSizesWithDescriptor(&plan);
        let scene = Scene {
            raw: self.allocate_shape(sizes.accelerationStructureSize)?,
            plan,
            scratch: self.allocate(sizes.buildScratchBufferSize as u64, BufferKind::Device)?,
            records,
            source,
            limit: count,
        };
        self.submit_once(|record| {
            scene.record(record, &self.instances, &self.table, self.spare_handle(), count)
        })?;
        self.bind_scene(scene.raw.gpuResourceID());
        self.drop_scene();
        self.tlas = Some(scene);
        Ok(())
    }

    pub(crate) fn spare_handle(&self) -> u64 {
        self.spare.as_ref().map_or(0, |shape| handle(&shape.raw))
    }

    pub(crate) fn drop_scene(&mut self) {
        if let Some(scene) = self.tlas.take() {
            self.residency.remove(ProtocolObject::from_ref(&*scene.raw));
            self.discard(scene.scratch);
            self.discard(scene.records);
        }
    }

    pub(crate) fn drop_shape(&mut self, id: BlasId) {
        if let Some(shape) = self.accels[id.0 as usize].take() {
            self.discard_shape(shape);
        }
    }
}

impl Scene {
    fn record(
        &self,
        record: &mut Recorder,
        convert: &Computing,
        table: &ProtocolObject<dyn MTLBuffer>,
        spare: u64,
        count: u32,
    ) -> Result<()> {
        if count > 0 {
            let encoder = record.compute(table)?;
            let job = [spare as u32, (spare >> 32) as u32, count, 0];
            encoder.setComputePipelineState(&convert.raw);
            unsafe {
                encoder.setBuffer_offset_atIndex(Some(&self.source), 0, SOURCE_SLOT);
                encoder.setBuffer_offset_atIndex(Some(&self.records.raw), 0, TARGET_SLOT);
                encoder.setBytes_length_atIndex(NonNull::from(&job).cast(), size_of_val(&job), JOB_SLOT);
            }
            let groups = extent(count.div_ceil(convert.group.width as u32), 1);
            encoder.dispatchThreadgroups_threadsPerThreadgroup(groups, convert.group);
        }
        self.plan.setInstanceCount(count as usize);
        record
            .build()?
            .buildAccelerationStructure_descriptor_scratchBuffer_scratchBufferOffset(
                &self.raw,
                &self.plan,
                &self.scratch.raw,
                0,
            );
        Ok(())
    }
}

impl Commands<'_> {
    pub fn refit_blas(&mut self, name: &'static str, ids: &[BlasId]) {
        if ids.is_empty() {
            return;
        }
        let Ok(encoder) = self.record.build() else { return };
        self.start(name);
        for (raw, plan, scratch) in ids.iter().filter_map(|id| self.gpu.dynamic(*id)) {
            unsafe {
                encoder.refitAccelerationStructure_descriptor_destination_scratchBuffer_scratchBufferOffset(
                    raw,
                    plan,
                    None,
                    Some(&scratch.raw),
                    0,
                );
            }
        }
        self.stop();
    }

    pub fn rebuild_blas(&mut self, name: &'static str, id: BlasId) {
        let Ok(encoder) = self.record.build() else { return };
        self.start(name);
        if let Some((raw, plan, scratch)) = self.gpu.dynamic(id) {
            encoder.buildAccelerationStructure_descriptor_scratchBuffer_scratchBufferOffset(
                raw,
                plan,
                &scratch.raw,
                0,
            );
        }
        self.stop();
    }

    pub fn build_tlas(&mut self, name: &'static str, count: u32) {
        if self.gpu.tlas.is_none() || self.record.compute(&self.gpu.table).is_err() {
            return;
        }
        self.start(name);
        let gpu = &*self.gpu;
        if let Some(scene) = &gpu.tlas {
            let count = count.min(scene.limit);
            let spare = gpu.spare_handle();
            let _ = scene.record(&mut self.record, &gpu.instances, &gpu.table, spare, count);
        }
        self.stop();
    }
}

impl Gpu {
    fn dynamic(&self, id: BlasId) -> Option<(&RawShape, &Plan, &Buffer)> {
        let shape = self.shape(id)?;
        let (plan, scratch) = shape.refit.as_ref()?;
        Some((&shape.raw, plan, scratch))
    }
}
