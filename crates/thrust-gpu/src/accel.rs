use crate::commands::Commands;
use crate::context::Context;
use crate::device::Gpu;
use crate::failed;
use crate::memory::Memory;
use crate::resources::{Buffer, BufferId, BufferKind};
use ash::vk;
use thrust_core::Result;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BlasId(pub(crate) u32);

#[derive(Clone, Copy)]
pub struct BlasGeometry {
    pub vertices: BufferId,
    pub vertex_offset: u64,
    pub vertex_stride: u64,
    pub vertex_count: u32,
    pub indices: BufferId,
    pub index_offset: u64,
    pub index_count: u32,
    pub opaque: bool,
}

pub(crate) struct Accel {
    pub raw: vk::AccelerationStructureKHR,
    buffer: Buffer,
    address: u64,
}

impl Accel {
    pub fn new(
        context: &Context,
        memory: &mut Memory,
        kind: vk::AccelerationStructureTypeKHR,
        size: u64,
    ) -> Result<Self> {
        let buffer = Buffer::new(context, memory, size, BufferKind::AccelStorage)?;
        let raw = create_structure(context, buffer.raw, 0, size, kind)?;
        let info = vk::AccelerationStructureDeviceAddressInfoKHR::default().acceleration_structure(raw);
        let address = unsafe { context.accel.get_acceleration_structure_device_address(&info) };
        Ok(Self { raw, buffer, address })
    }

    pub fn destroy(&self, context: &Context, memory: &mut Memory) {
        unsafe { context.accel.destroy_acceleration_structure(self.raw, None) };
        self.buffer.destroy(context, memory);
    }
}

pub(crate) fn create_structure(
    context: &Context,
    buffer: vk::Buffer,
    offset: u64,
    size: u64,
    kind: vk::AccelerationStructureTypeKHR,
) -> Result<vk::AccelerationStructureKHR> {
    let info = vk::AccelerationStructureCreateInfoKHR::default()
        .buffer(buffer)
        .offset(offset)
        .size(size)
        .ty(kind);
    unsafe { context.accel.create_acceleration_structure(&info, None) }
        .map_err(failed("create acceleration structure"))
}

pub(crate) struct Refit {
    pub(crate) geometries: Vec<vk::AccelerationStructureGeometryKHR<'static>>,
    pub(crate) ranges: Vec<vk::AccelerationStructureBuildRangeInfoKHR>,
    pub(crate) scratch: Buffer,
}

impl Refit {
    pub fn new(
        geometries: Vec<vk::AccelerationStructureGeometryKHR<'static>>,
        ranges: Vec<vk::AccelerationStructureBuildRangeInfoKHR>,
        scratch: Buffer,
    ) -> Self {
        Self {
            geometries,
            ranges,
            scratch,
        }
    }

    pub fn destroy(&self, context: &Context, memory: &mut Memory) {
        self.scratch.destroy(context, memory);
    }
}

pub(crate) const TRACED: vk::BuildAccelerationStructureFlagsKHR =
    vk::BuildAccelerationStructureFlagsKHR::PREFER_FAST_TRACE;
pub(crate) const BLAS: vk::AccelerationStructureTypeKHR = vk::AccelerationStructureTypeKHR::BOTTOM_LEVEL;
const SHAPES_AT_ONCE: usize = 64;
const TLAS: vk::AccelerationStructureTypeKHR = vk::AccelerationStructureTypeKHR::TOP_LEVEL;

fn refit_flags() -> vk::BuildAccelerationStructureFlagsKHR {
    TRACED | vk::BuildAccelerationStructureFlagsKHR::ALLOW_UPDATE
}

pub(crate) fn build_info<'a>(
    kind: vk::AccelerationStructureTypeKHR,
    flags: vk::BuildAccelerationStructureFlagsKHR,
    geometries: &'a [vk::AccelerationStructureGeometryKHR<'a>],
) -> vk::AccelerationStructureBuildGeometryInfoKHR<'a> {
    vk::AccelerationStructureBuildGeometryInfoKHR::default()
        .ty(kind)
        .flags(flags)
        .mode(vk::BuildAccelerationStructureModeKHR::BUILD)
        .geometries(geometries)
}

pub(crate) fn triangle_geometry(
    [vertices, indices]: [u64; 2],
    stride: u64,
    count: u32,
    opaque: bool,
) -> vk::AccelerationStructureGeometryKHR<'static> {
    let triangles = vk::AccelerationStructureGeometryTrianglesDataKHR::default()
        .vertex_format(vk::Format::R32G32B32_SFLOAT)
        .vertex_data(vk::DeviceOrHostAddressConstKHR {
            device_address: vertices,
        })
        .vertex_stride(stride)
        .max_vertex(count - 1)
        .index_type(vk::IndexType::UINT32)
        .index_data(vk::DeviceOrHostAddressConstKHR {
            device_address: indices,
        });
    let flags = if opaque {
        vk::GeometryFlagsKHR::OPAQUE
    } else {
        vk::GeometryFlagsKHR::NO_DUPLICATE_ANY_HIT_INVOCATION
    };
    vk::AccelerationStructureGeometryKHR::default()
        .geometry_type(vk::GeometryTypeKHR::TRIANGLES)
        .geometry(vk::AccelerationStructureGeometryDataKHR { triangles })
        .flags(flags)
}

pub(crate) fn ranges(counts: &[u32]) -> Vec<vk::AccelerationStructureBuildRangeInfoKHR> {
    counts
        .iter()
        .map(|count| vk::AccelerationStructureBuildRangeInfoKHR::default().primitive_count(*count))
        .collect()
}

impl Gpu {
    pub(crate) fn stand_ins(&mut self, count: usize) -> Vec<BlasId> {
        let first = self.accels.len();
        self.accels.resize_with(first + count, || None);
        (first..first + count).map(|index| BlasId(index as u32)).collect()
    }

    pub fn create_dynamic_blas(&mut self, parts: &[BlasGeometry]) -> Result<BlasId> {
        if !self.context.rays {
            return Ok(self.stand_ins(1)[0]);
        }
        let (geometries, counts) = self.triangles(parts)?;
        let (built, scratch) = self.build(BLAS, refit_flags(), &geometries, &counts)?;
        let refit = Refit {
            geometries,
            ranges: ranges(&counts),
            scratch,
        };
        Ok(self.add_shape(built, Some(refit)))
    }

    pub fn create_dynamic_shapes<'a>(
        &mut self,
        shapes: impl Iterator<Item = &'a [BlasGeometry]>,
    ) -> Result<Vec<BlasId>> {
        if !self.context.rays {
            return Ok(self.stand_ins(shapes.count()));
        }
        let mut ids = Vec::new();
        let mut shapes = shapes.peekable();
        while shapes.peek().is_some() {
            let mut batch = Vec::with_capacity(SHAPES_AT_ONCE);
            for parts in shapes.by_ref().take(SHAPES_AT_ONCE) {
                let (geometries, counts) = self.triangles(parts)?;
                let (accel, scratch) = self.reserve(BLAS, refit_flags(), &geometries, &counts)?;
                let refit = Refit {
                    geometries,
                    ranges: ranges(&counts),
                    scratch,
                };
                batch.push((accel, refit));
            }
            self.submit_once(|_, commands| {
                for (accel, refit) in &batch {
                    let info = build_info(BLAS, refit_flags(), &refit.geometries)
                        .dst_acceleration_structure(accel.raw)
                        .scratch_data(vk::DeviceOrHostAddressKHR {
                            device_address: refit.scratch.address,
                        });
                    unsafe { build_one(&self.context.accel, commands, &info, &refit.ranges) };
                }
            })?;
            let built = batch.into_iter();
            ids.extend(built.map(|(accel, refit)| self.add_shape(accel, Some(refit))));
        }
        Ok(ids)
    }

    pub(crate) fn add_shape(&mut self, accel: Accel, refit: Option<Refit>) -> BlasId {
        self.accels.push(Some((accel, refit)));
        let id = BlasId(self.accels.len() as u32 - 1);
        self.scopes.note_shape(id);
        id
    }

    pub(crate) fn shape(&self, id: BlasId) -> Option<&(Accel, Option<Refit>)> {
        self.accels.get(id.0 as usize)?.as_ref()
    }

    pub fn blas_address(&self, id: BlasId) -> u64 {
        self.shape(id).map_or(0, |(accel, _)| accel.address)
    }

    pub fn create_tlas(&mut self, instances: BufferId, count: u32) -> Result<()> {
        if !self.context.rays {
            return Ok(());
        }
        self.wait_idle()?;
        let data = vk::AccelerationStructureGeometryInstancesDataKHR::default().data(
            vk::DeviceOrHostAddressConstKHR {
                device_address: self.address(instances)?,
            },
        );
        let geometries = vec![
            vk::AccelerationStructureGeometryKHR::default()
                .geometry_type(vk::GeometryTypeKHR::INSTANCES)
                .geometry(vk::AccelerationStructureGeometryDataKHR { instances: data }),
        ];
        let (built, scratch) = self.build(TLAS, TRACED, &geometries, &[count])?;
        let raws = [built.raw];
        let mut accel_write =
            vk::WriteDescriptorSetAccelerationStructureKHR::default().acceleration_structures(&raws);
        let write = vk::WriteDescriptorSet::default()
            .dst_set(self.set)
            .dst_binding(3)
            .descriptor_count(1)
            .descriptor_type(vk::DescriptorType::ACCELERATION_STRUCTURE_KHR)
            .push_next(&mut accel_write);
        unsafe { self.context.device.update_descriptor_sets(&[write], &[]) };
        let refit = Refit {
            geometries,
            ranges: ranges(&[count]),
            scratch,
        };
        if let Some((old, rebuild)) = self.tlas.replace((built, refit)) {
            old.destroy(&self.context, &mut self.memory);
            rebuild.destroy(&self.context, &mut self.memory);
        }
        Ok(())
    }

    pub(crate) fn triangles(
        &self,
        parts: &[BlasGeometry],
    ) -> Result<(Vec<vk::AccelerationStructureGeometryKHR<'static>>, Vec<u32>)> {
        let mut geometries = Vec::with_capacity(parts.len());
        let mut counts = Vec::with_capacity(parts.len());
        for part in parts {
            let vertices = self.buffer(part.vertices)?.address + part.vertex_offset;
            let indices = self.buffer(part.indices)?.address + part.index_offset;
            geometries.push(triangle_geometry(
                [vertices, indices],
                part.vertex_stride,
                part.vertex_count,
                part.opaque,
            ));
            counts.push(part.index_count / 3);
        }
        Ok((geometries, counts))
    }

    pub(crate) fn reserve(
        &mut self,
        kind: vk::AccelerationStructureTypeKHR,
        flags: vk::BuildAccelerationStructureFlagsKHR,
        geometries: &[vk::AccelerationStructureGeometryKHR<'_>],
        counts: &[u32],
    ) -> Result<(Accel, Buffer)> {
        let info = build_info(kind, flags, geometries);
        let mut sizes = vk::AccelerationStructureBuildSizesInfoKHR::default();
        unsafe {
            self.context.accel.get_acceleration_structure_build_sizes(
                vk::AccelerationStructureBuildTypeKHR::DEVICE,
                &info,
                counts,
                &mut sizes,
            );
        }
        let accel = Accel::new(
            &self.context,
            &mut self.memory,
            kind,
            sizes.acceleration_structure_size,
        )?;
        let scratch_size = sizes.build_scratch_size.max(sizes.update_scratch_size);
        let scratch = Buffer::new(&self.context, &mut self.memory, scratch_size, BufferKind::Device)?;
        Ok((accel, scratch))
    }

    fn build(
        &mut self,
        kind: vk::AccelerationStructureTypeKHR,
        flags: vk::BuildAccelerationStructureFlagsKHR,
        geometries: &[vk::AccelerationStructureGeometryKHR<'_>],
        counts: &[u32],
    ) -> Result<(Accel, Buffer)> {
        let (accel, scratch) = self.reserve(kind, flags, geometries, counts)?;
        let info = build_info(kind, flags, geometries)
            .dst_acceleration_structure(accel.raw)
            .scratch_data(vk::DeviceOrHostAddressKHR {
                device_address: scratch.address,
            });
        let ranges = ranges(counts);
        self.submit_once(|_, commands| unsafe {
            self.context
                .accel
                .cmd_build_acceleration_structures(commands, &[info], &[&ranges]);
        })?;
        Ok((accel, scratch))
    }
}

pub(crate) unsafe fn build_one(
    accel: &ash::khr::acceleration_structure::Device,
    commands: vk::CommandBuffer,
    info: &vk::AccelerationStructureBuildGeometryInfoKHR<'_>,
    ranges: &[vk::AccelerationStructureBuildRangeInfoKHR],
) {
    let first = ranges.as_ptr();
    unsafe { (accel.fp().cmd_build_acceleration_structures_khr)(commands, 1, info, &first) };
}

impl Commands<'_> {
    pub fn refit_blas(&mut self, name: &'static str, ids: &[BlasId]) {
        self.renew(name, ids, true);
    }

    pub fn rebuild_shapes(&mut self, name: &'static str, ids: &[BlasId]) {
        self.renew(name, ids, false);
    }

    fn renew(&mut self, name: &'static str, ids: &[BlasId], refit_only: bool) {
        if ids.is_empty() {
            return;
        }
        let gpu = &*self.gpu;
        gpu.frames[gpu.frame].time(&gpu.context.device, self.raw, name, |raw| {
            for (accel, refit) in ids.iter().filter_map(|id| gpu.shape(*id)) {
                let Some(refit) = refit else { continue };
                let info = build_info(BLAS, refit_flags(), &refit.geometries);
                let info = if refit_only {
                    info.mode(vk::BuildAccelerationStructureModeKHR::UPDATE)
                        .src_acceleration_structure(accel.raw)
                } else {
                    info
                };
                let info =
                    info.dst_acceleration_structure(accel.raw)
                        .scratch_data(vk::DeviceOrHostAddressKHR {
                            device_address: refit.scratch.address,
                        });
                unsafe {
                    build_one(&gpu.context.accel, raw, &info, &refit.ranges);
                }
            }
        });
    }

    pub fn rebuild_blas(&mut self, name: &'static str, id: BlasId) {
        let gpu = &*self.gpu;
        if let Some((accel, Some(refit))) = gpu.shape(id) {
            let info = build_info(BLAS, refit_flags(), &refit.geometries)
                .dst_acceleration_structure(accel.raw)
                .scratch_data(vk::DeviceOrHostAddressKHR {
                    device_address: refit.scratch.address,
                });
            gpu.frames[gpu.frame].time(&gpu.context.device, self.raw, name, |raw| unsafe {
                build_one(&gpu.context.accel, raw, &info, &refit.ranges);
            });
        }
    }

    pub fn build_tlas(&mut self, name: &'static str, count: u32) {
        let gpu = &*self.gpu;
        let Some((accel, rebuild)) = &gpu.tlas else { return };
        let limit = rebuild.ranges[0].primitive_count;
        let ranges = [rebuild.ranges[0].primitive_count(count.min(limit))];
        let info = build_info(TLAS, TRACED, &rebuild.geometries)
            .dst_acceleration_structure(accel.raw)
            .scratch_data(vk::DeviceOrHostAddressKHR {
                device_address: rebuild.scratch.address,
            });
        gpu.frames[gpu.frame].time(&gpu.context.device, self.raw, name, |raw| unsafe {
            build_one(&gpu.context.accel, raw, &info, &ranges);
        });
    }
}
