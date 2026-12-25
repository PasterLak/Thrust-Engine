use crate::accel::{BLAS, TRACED, build_info, create_structure, ranges};
use crate::commands::Commands;
use crate::device::{FRAMES, Gpu};
use crate::ranges::Ranges;
use crate::resources::{BufferId, BufferKind};
use ash::vk;
use thrust_core::bytemuck;
use thrust_core::{Error, Result};

const SHAPE_ALIGNMENT: u64 = 256;
const DATA_ALIGNMENT: u64 = 16;

#[derive(Clone, Copy, Debug)]
pub struct PoolSize {
    pub geometry: u64,
    pub shapes: u64,
    pub scratch: u64,
    pub mesh_upload: u64,
    pub patch_upload: u64,
}

pub struct PooledPart<'a> {
    pub vertices: &'a [u8],
    pub stride: u64,
    pub indices: &'a [u32],
    pub opaque: bool,
}

pub struct PooledMesh {
    pub id: u32,
    pub blas: u64,
    pub parts: Vec<[u64; 2]>,
}

struct Entry {
    raw: vk::AccelerationStructureKHR,
    geometry: [u64; 2],
    shape: [u64; 2],
}

struct Build {
    geometries: Vec<vk::AccelerationStructureGeometryKHR<'static>>,
    ranges: Vec<vk::AccelerationStructureBuildRangeInfoKHR>,
    raw: vk::AccelerationStructureKHR,
    scratch: u64,
}

struct Patch {
    target: BufferId,
    source: u64,
    offset: u64,
    size: u64,
}

pub(crate) struct Pool {
    size: PoolSize,
    geometry: BufferId,
    shapes: BufferId,
    scratch: BufferId,
    staging: [BufferId; FRAMES],
    free_geometry: Ranges,
    free_shapes: Ranges,
    entries: Vec<Option<Entry>>,
    vacant: Vec<u32>,
    retired: Vec<(u32, u32)>,
    pending: Vec<u8>,
    mesh_bytes: u64,
    scratch_used: u64,
    patches: Vec<Patch>,
    builds: Vec<Build>,
}

fn no_pool() -> Error {
    Error::new("gpu.pool", "no mesh pool is open")
}

fn full(what: &str) -> Error {
    Error::new("gpu.pool_full", format!("the mesh pool has no room for {what}"))
}

fn busy() -> Error {
    Error::new("gpu.pool_busy", "the upload limit of this frame is reached")
}

impl Pool {
    pub fn geometry(&self) -> BufferId {
        self.geometry
    }

    fn queue(&mut self, target: BufferId, offset: u64, bytes: &[u8]) {
        let source = self.pending.len() as u64;
        self.pending.extend_from_slice(bytes);
        self.pending
            .resize(self.pending.len().next_multiple_of(DATA_ALIGNMENT as usize), 0);
        self.patches.push(Patch {
            target,
            source,
            offset,
            size: bytes.len() as u64,
        });
    }
}

impl Gpu {
    pub fn open_pool(&mut self, size: PoolSize) -> Result<()> {
        self.close_pool()?;
        let upload = size.mesh_upload + size.patch_upload;
        let alignment = self.context.scratch_alignment.max(SHAPE_ALIGNMENT);
        let mut create = |size: u64, kind| self.create_buffer(size.max(256), kind);
        self.pool = Some(Pool {
            size,
            geometry: create(size.geometry, BufferKind::Device)?,
            shapes: create(size.shapes, BufferKind::AccelStorage)?,
            scratch: create(size.scratch + alignment, BufferKind::Device)?,
            staging: [
                create(upload, BufferKind::Upload)?,
                create(upload, BufferKind::Upload)?,
            ],
            free_geometry: Ranges::new(size.geometry),
            free_shapes: Ranges::new(size.shapes),
            entries: Vec::new(),
            vacant: Vec::new(),
            retired: Vec::new(),
            pending: Vec::new(),
            mesh_bytes: 0,
            scratch_used: 0,
            patches: Vec::new(),
            builds: Vec::new(),
        });
        Ok(())
    }

    pub fn close_pool(&mut self) -> Result<()> {
        let Some(pool) = self.pool.take() else {
            return Ok(());
        };
        self.wait_idle()?;
        for entry in pool.entries.iter().flatten() {
            unsafe {
                self.context.accel.destroy_acceleration_structure(entry.raw, None);
            }
        }
        for buffer in [pool.geometry, pool.shapes, pool.scratch]
            .into_iter()
            .chain(pool.staging)
        {
            self.release_buffer(buffer)?;
        }
        Ok(())
    }

    pub fn patch(&mut self, target: BufferId, offset: u64, bytes: &[u8]) -> Result<()> {
        let limit = self.buffer(target)?.size;
        let pool = self.pool.as_mut().ok_or_else(no_pool)?;
        let size = bytes.len() as u64;
        if offset + size > limit || !(offset | size).is_multiple_of(4) || size == 0 {
            return Err(Error::new("gpu.patch", "range is out of bounds or not aligned"));
        }
        let room = pool.size.patch_upload + pool.mesh_bytes;
        if pool.pending.len() as u64 + size.next_multiple_of(DATA_ALIGNMENT) > room {
            return Err(busy());
        }
        pool.queue(target, offset, bytes);
        Ok(())
    }

    pub fn pool_mesh(&mut self, parts: &[PooledPart<'_>]) -> Result<PooledMesh> {
        let pool = self.pool.as_ref().ok_or_else(no_pool)?;
        let (geometry, scratch) = (pool.geometry, pool.scratch);
        let mut places = Vec::with_capacity(parts.len());
        let mut size = 0u64;
        for part in parts {
            let vertices = size;
            let indices = (vertices + part.vertices.len() as u64).next_multiple_of(DATA_ALIGNMENT);
            size = (indices + size_of_val(part.indices) as u64).next_multiple_of(DATA_ALIGNMENT);
            places.push([vertices, indices]);
        }
        if size == 0 || size > pool.size.mesh_upload {
            return Err(full("a mesh of this size"));
        }
        if pool.mesh_bytes + size > pool.size.mesh_upload {
            return Err(busy());
        }
        let base = self.address(geometry)?;
        let counts: Vec<_> = parts.iter().map(|part| part.indices.len() as u32 / 3).collect();
        let sizes = self.pooled_sizes(parts, &places, base, &counts);
        let alignment = self.context.scratch_alignment.max(SHAPE_ALIGNMENT);
        let scratch_base = self.address(scratch)?.next_multiple_of(alignment);
        let pool = self.pool.as_mut().ok_or_else(no_pool)?;
        let needed = sizes.build_scratch_size.next_multiple_of(alignment);
        if needed > pool.size.scratch {
            return Err(full("the build of this mesh"));
        }
        if pool.scratch_used + needed > pool.size.scratch {
            return Err(busy());
        }
        let start = pool
            .free_geometry
            .take(size, DATA_ALIGNMENT)
            .ok_or_else(|| full("more geometry"))?;
        let shape_size = sizes
            .acceleration_structure_size
            .next_multiple_of(SHAPE_ALIGNMENT);
        let Some(shape) = pool.free_shapes.take(shape_size, SHAPE_ALIGNMENT) else {
            pool.free_geometry.give(start, size);
            return Err(full("more acceleration structures"));
        };
        let scratch = scratch_base + pool.scratch_used;
        let shapes = pool.shapes;
        let storage = self.buffer(shapes)?.raw;
        let raw = match create_structure(&self.context, storage, shape, shape_size, BLAS) {
            Ok(raw) => raw,
            Err(error) => {
                let pool = self.pool.as_mut().ok_or_else(no_pool)?;
                pool.free_geometry.give(start, size);
                pool.free_shapes.give(shape, shape_size);
                return Err(error);
            }
        };
        let info = vk::AccelerationStructureDeviceAddressInfoKHR::default().acceleration_structure(raw);
        let blas = unsafe {
            self.context
                .accel
                .get_acceleration_structure_device_address(&info)
        };
        let geometries = describe(parts, &places, base + start);
        let pool = self.pool.as_mut().ok_or_else(no_pool)?;
        for (part, [vertices, indices]) in parts.iter().zip(&places) {
            pool.queue(geometry, start + vertices, part.vertices);
            pool.queue(geometry, start + indices, bytemuck::cast_slice(part.indices));
        }
        pool.mesh_bytes += size;
        pool.scratch_used += needed;
        pool.builds.push(Build {
            geometries,
            ranges: ranges(&counts),
            raw,
            scratch,
        });
        let entry = Some(Entry {
            raw,
            geometry: [start, size],
            shape: [shape, shape_size],
        });
        let id = match pool.vacant.pop() {
            Some(id) => {
                pool.entries[id as usize] = entry;
                id
            }
            None => {
                pool.entries.push(entry);
                pool.entries.len() as u32 - 1
            }
        };
        let parts = places
            .iter()
            .map(|place| place.map(|offset| base + start + offset))
            .collect();
        Ok(PooledMesh { id, blas, parts })
    }

    fn pooled_sizes(
        &self,
        parts: &[PooledPart<'_>],
        places: &[[u64; 2]],
        base: u64,
        counts: &[u32],
    ) -> vk::AccelerationStructureBuildSizesInfoKHR<'static> {
        let geometries = describe(parts, places, base);
        let mut sizes = vk::AccelerationStructureBuildSizesInfoKHR::default();
        unsafe {
            self.context.accel.get_acceleration_structure_build_sizes(
                vk::AccelerationStructureBuildTypeKHR::DEVICE,
                &build_info(BLAS, TRACED, &geometries),
                counts,
                &mut sizes,
            );
        }
        sizes
    }

    pub fn free_mesh(&mut self, id: u32) {
        if let Some(pool) = &mut self.pool {
            pool.retired.push((id, FRAMES as u32));
        }
    }

    pub fn pool_bytes(&self) -> [u64; 2] {
        self.pool.as_ref().map_or([0; 2], |pool| {
            [
                pool.size.geometry - pool.free_geometry.available(),
                pool.size.shapes - pool.free_shapes.available(),
            ]
        })
    }

    pub fn upload_pool(&mut self) -> Result<()> {
        let slot = self.frame;
        let Some(pool) = &mut self.pool else { return Ok(()) };
        let mut index = 0;
        while index < pool.retired.len() {
            let (id, frames) = pool.retired[index];
            if frames > 0 {
                pool.retired[index].1 -= 1;
                index += 1;
                continue;
            }
            pool.retired.swap_remove(index);
            if let Some(entry) = pool.entries[id as usize].take() {
                unsafe {
                    self.context.accel.destroy_acceleration_structure(entry.raw, None);
                }
                pool.free_geometry.give(entry.geometry[0], entry.geometry[1]);
                pool.free_shapes.give(entry.shape[0], entry.shape[1]);
                pool.vacant.push(id);
            }
        }
        if pool.pending.is_empty() {
            return Ok(());
        }
        let staging = pool.staging[slot];
        let pending = std::mem::take(&mut pool.pending);
        let written = self.write(staging, 0, &pending);
        if let Some(pool) = &mut self.pool {
            pool.pending = pending;
            pool.pending.clear();
            pool.mesh_bytes = 0;
            pool.scratch_used = 0;
        }
        written
    }
}

fn describe(
    parts: &[PooledPart<'_>],
    places: &[[u64; 2]],
    base: u64,
) -> Vec<vk::AccelerationStructureGeometryKHR<'static>> {
    let shapes = parts.iter().zip(places).map(|(part, [vertices, indices])| {
        crate::accel::triangle_geometry(
            [base + vertices, base + indices],
            part.stride,
            (part.vertices.len() as u64 / part.stride) as u32,
            part.opaque,
        )
    });
    shapes.collect()
}

impl Commands<'_> {
    pub fn update_pool(&mut self) -> Result<()> {
        let Some(pool) = &mut self.gpu.pool else {
            return Ok(());
        };
        if pool.patches.is_empty() {
            return Ok(());
        }
        let mut patches = std::mem::take(&mut pool.patches);
        let mut builds = std::mem::take(&mut pool.builds);
        let staging = pool.staging[self.gpu.frame];
        let staging = self.gpu.buffer(staging)?.raw;
        self.timed("pool_copy", |device, raw| {
            for patch in &patches {
                let Ok(target) = self.gpu.buffer(patch.target) else {
                    continue;
                };
                let copy = [vk::BufferCopy::default()
                    .src_offset(patch.source)
                    .dst_offset(patch.offset)
                    .size(patch.size)];
                unsafe { device.cmd_copy_buffer(raw, staging, target.raw, &copy) };
            }
        });
        self.full_barrier();
        if !builds.is_empty() {
            self.timed("pool_build", |_, raw| {
                for build in &builds {
                    let info = build_info(BLAS, TRACED, &build.geometries)
                        .dst_acceleration_structure(build.raw)
                        .scratch_data(vk::DeviceOrHostAddressKHR {
                            device_address: build.scratch,
                        });
                    unsafe {
                        self.gpu.context.accel.cmd_build_acceleration_structures(
                            raw,
                            &[info],
                            &[&build.ranges],
                        );
                    }
                }
            });
            self.full_barrier();
        }
        patches.clear();
        builds.clear();
        if let Some(pool) = &mut self.gpu.pool {
            pool.patches = patches;
            pool.builds = builds;
        }
        Ok(())
    }
}
