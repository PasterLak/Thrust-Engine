use crate::loading::{GeometryRecord, InstanceRecord};
use crate::scene::{Instance, SceneMesh, SceneRoom};
use thrust_asset::{Vertex, bounding_sphere};
use thrust_core::bytemuck::{self, Pod, Zeroable};
use thrust_core::{Error, Result};
use thrust_gpu::{BufferId, Gpu, PoolSize, PooledPart, Ranges};

const MEGABYTE: u64 = 1 << 20;
const LEAST_PATCH: u64 = 1 << 16;

pub(crate) struct Slots {
    first: usize,
    generations: Vec<u32>,
    used: Vec<bool>,
    vacant: Vec<u32>,
    highest: usize,
    limit: usize,
}

impl Slots {
    pub fn new(first: usize, limit: usize) -> Self {
        Self {
            first,
            generations: Vec::with_capacity(limit),
            used: Vec::with_capacity(limit),
            vacant: Vec::with_capacity(limit),
            highest: 0,
            limit,
        }
    }

    pub fn take(&mut self) -> Option<(usize, usize)> {
        let slot = match self.vacant.pop() {
            Some(slot) => slot as usize,
            None if self.generations.len() < self.limit => {
                self.generations.push(0);
                self.used.push(false);
                self.generations.len() - 1
            }
            None => return None,
        };
        self.generations[slot] = self.generations[slot].wrapping_add(1).max(1);
        self.used[slot] = true;
        self.highest = self.highest.max(slot + 1);
        Some((
            slot,
            (self.first + slot) | ((self.generations[slot] as usize) << 32),
        ))
    }

    pub fn find(&self, id: usize) -> Option<usize> {
        let slot = (id & 0xffff_ffff).checked_sub(self.first)?;
        let known = self.generations.get(slot).copied()? as usize == id >> 32;
        (known && self.used[slot]).then_some(slot)
    }

    pub fn give(&mut self, slot: usize) {
        self.used[slot] = false;
        self.vacant.push(slot as u32);
        while self.highest > 0 && !self.used[self.highest - 1] {
            self.highest -= 1;
        }
    }

    pub fn first(&self) -> usize {
        self.first
    }

    pub fn highest(&self) -> usize {
        self.highest
    }
}

pub(crate) struct Table<T> {
    buffer: BufferId,
    first: usize,
    records: Vec<T>,
    dirty: Vec<u32>,
    marked: Vec<bool>,
}

impl<T: Pod> Table<T> {
    pub fn new(buffer: BufferId, first: usize, count: usize) -> Self {
        Self {
            buffer,
            first,
            records: vec![T::zeroed(); count],
            dirty: Vec::with_capacity(count),
            marked: vec![false; count],
        }
    }

    pub fn set(&mut self, slot: usize, record: T) {
        self.records[slot] = record;
        if !std::mem::replace(&mut self.marked[slot], true) {
            self.dirty.push(slot as u32);
        }
    }

    pub fn flush(&mut self, gpu: &mut Gpu) -> Result<()> {
        self.dirty.sort_unstable();
        let size = size_of::<T>();
        for run in self.dirty.chunk_by(|a, b| a + 1 == *b) {
            let (start, end) = (run[0] as usize, run[0] as usize + run.len());
            let bytes = bytemuck::cast_slice(&self.records[start..end]);
            gpu.patch(self.buffer, ((self.first + start) * size) as u64, bytes)?;
            self.marked[start..end].fill(false);
        }
        self.dirty.clear();
        Ok(())
    }
}

#[derive(Clone, Default)]
struct LiveMesh {
    pooled: u32,
    blas: u64,
    first_part: usize,
    parts: usize,
    users: u32,
}

pub(crate) struct LiveBuffers {
    pub instances: BufferId,
    pub geometries: BufferId,
    pub bounds: Option<BufferId>,
}

pub(crate) struct Live {
    slots: Slots,
    instances: Table<InstanceRecord>,
    owners: Vec<Option<usize>>,
    mesh_slots: Slots,
    meshes: Vec<LiveMesh>,
    parts: Ranges,
    first_part: usize,
    geometries: Table<GeometryRecord>,
    bounds: Option<Table<MeshBounds>>,
    shapes: Vec<Option<(u64, u32)>>,
    removed: Vec<u32>,
    instance_buffer: BufferId,
    removals: usize,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct MeshBounds {
    pub center: [f32; 3],
    pub radius: f32,
    pub first_cluster: u32,
    pub cluster_count: u32,
    pub triangles: u32,
    pub drips: u32,
}

pub(crate) fn limit(what: &str) -> Error {
    Error::new("render.room", format!("SceneDesc::room has no place for {what}"))
}

pub(crate) fn unknown(what: &str) -> Error {
    Error::new(
        "render.unknown",
        format!("this {what} does not exist or was removed"),
    )
}

impl Live {
    pub fn new(
        gpu: &mut Gpu,
        room: &SceneRoom,
        buffers: &LiveBuffers,
        [instances, parts]: [usize; 2],
        shapes: Vec<Option<(u64, u32)>>,
    ) -> Result<Self> {
        let records = room.instances * size_of::<InstanceRecord>()
            + room.parts * (size_of::<GeometryRecord>() + size_of::<MeshBounds>());
        let removals = LEAST_PATCH as usize / size_of::<InstanceRecord>();
        let megabytes = u64::from(room.megabytes) * MEGABYTE;
        gpu.open_pool(PoolSize {
            geometry: megabytes / 3,
            shapes: megabytes - megabytes / 3,
            scratch: u64::from(room.upload_megabytes) * MEGABYTE,
            mesh_upload: u64::from(room.upload_megabytes) * MEGABYTE,
            patch_upload: records as u64 * 2 + LEAST_PATCH,
        })?;
        Ok(Self {
            slots: Slots::new(instances, room.instances),
            instances: Table::new(buffers.instances, instances, room.instances),
            owners: vec![None; room.instances],
            mesh_slots: Slots::new(shapes.len(), room.meshes),
            meshes: vec![LiveMesh::default(); room.meshes],
            parts: Ranges::new(room.parts as u64),
            first_part: parts,
            geometries: Table::new(buffers.geometries, parts, room.parts),
            bounds: buffers.bounds.map(|buffer| Table::new(buffer, parts, room.parts)),
            shapes,
            removed: Vec::with_capacity(removals),
            instance_buffer: buffers.instances,
            removals,
        })
    }

    pub fn instance_count(&self) -> usize {
        self.slots.first + self.slots.highest()
    }

    pub fn add_mesh(
        &mut self,
        gpu: &mut Gpu,
        mesh: &SceneMesh,
        opaque: impl Fn(usize) -> Option<bool>,
    ) -> Result<usize> {
        if mesh.flexible {
            return Err(Error::new(
                "render.live_mesh",
                "a flexible mesh must be part of the scene",
            ));
        }
        if mesh.parts.is_empty() || mesh.parts.iter().any(|(_, part)| !sound(part)) {
            return Err(Error::new(
                "render.empty_mesh",
                "a mesh needs parts with valid triangles",
            ));
        }
        let pooled: Vec<_> = mesh
            .parts
            .iter()
            .map(|(material, part)| {
                Ok(PooledPart {
                    vertices: bytemuck::cast_slice(&part.vertices),
                    stride: size_of::<Vertex>() as u64,
                    indices: &part.indices,
                    opaque: opaque(*material).ok_or_else(|| unknown("material"))?,
                })
            })
            .collect::<Result<_>>()?;
        let count = mesh.parts.len() as u64;
        let first = self
            .parts
            .take(count, 1)
            .ok_or_else(|| limit("more mesh parts"))? as usize;
        let Some((slot, id)) = self.mesh_slots.take() else {
            self.parts.give(first as u64, count);
            return Err(limit("more meshes"));
        };
        let pooled = match gpu.pool_mesh(&pooled) {
            Ok(pooled) => pooled,
            Err(error) => {
                self.parts.give(first as u64, count);
                self.mesh_slots.give(slot);
                return Err(error);
            }
        };
        for (index, ((material, _), [vertices, indices])) in mesh.parts.iter().zip(&pooled.parts).enumerate()
        {
            let record = GeometryRecord {
                vertices: *vertices,
                indices: *indices,
                material: *material as u32,
                earlier: 0,
                rest: 0,
            };
            self.geometries.set(first + index, record);
        }
        if let Some(bounds) = &mut self.bounds {
            let (center, radius) = bounding_sphere(mesh.parts.iter().flat_map(|(_, part)| &part.vertices));
            let triangles = mesh.parts.iter().map(|(_, part)| part.triangle_count());
            bounds.set(
                first,
                MeshBounds {
                    center: center.to_array(),
                    radius,
                    first_cluster: 0,
                    cluster_count: 0,
                    triangles: triangles.sum::<usize>() as u32,
                    drips: 0,
                },
            );
        }
        self.meshes[slot] = LiveMesh {
            pooled: pooled.id,
            blas: pooled.blas,
            first_part: first,
            parts: mesh.parts.len(),
            users: 0,
        };
        Ok(id)
    }

    pub fn remove_mesh(&mut self, gpu: &mut Gpu, id: usize) -> Result<()> {
        let slot = self.mesh_slots.find(id).ok_or_else(|| unknown("mesh"))?;
        let mesh = &self.meshes[slot];
        if mesh.users > 0 {
            return Err(Error::new(
                "render.mesh_in_use",
                format!("{} instances use this mesh", mesh.users),
            ));
        }
        gpu.free_mesh(mesh.pooled);
        self.parts.give(mesh.first_part as u64, mesh.parts as u64);
        self.mesh_slots.give(slot);
        Ok(())
    }

    pub fn add_instance(&mut self, instance: &Instance, first_guide: usize) -> Result<(usize, usize)> {
        let live = self.mesh_slots.find(instance.mesh);
        let (blas, first) = match live {
            Some(slot) => {
                let mesh = &self.meshes[slot];
                (mesh.blas, (self.first_part + mesh.first_part) as u32)
            }
            None => self
                .shapes
                .get(instance.mesh)
                .copied()
                .ok_or_else(|| unknown("mesh"))?
                .ok_or_else(|| {
                    Error::new(
                        "render.live_actor",
                        "instances of a skinned mesh must be part of the scene",
                    )
                })?,
        };
        let (slot, id) = self.slots.take().ok_or_else(|| limit("more instances"))?;
        if let Some(mesh) = live {
            self.meshes[mesh].users += 1;
        }
        self.owners[slot] = live;
        self.instances.set(
            slot,
            InstanceRecord::new(instance, blas, first, Some(first_guide + slot)),
        );
        Ok((slot, id))
    }

    pub fn slot(&self, id: usize) -> Option<usize> {
        self.slots.find(id)
    }

    pub fn is_live(&self, id: usize) -> bool {
        id & 0xffff_ffff >= self.slots.first
    }

    pub fn remove_instance(&mut self, id: usize) -> Result<()> {
        if !self.is_live(id) {
            if self.removed.len() >= self.removals {
                return Err(Error::new(
                    "gpu.pool_busy",
                    "too many scene instances removed in one frame",
                ));
            }
            self.removed.push(id as u32);
            return Ok(());
        }
        let slot = self.slots.find(id).ok_or_else(|| unknown("instance"))?;
        if let Some(mesh) = self.owners[slot].take() {
            self.meshes[mesh].users -= 1;
        }
        self.instances.set(slot, InstanceRecord::zeroed());
        self.slots.give(slot);
        Ok(())
    }

    pub fn upload(&mut self, gpu: &mut Gpu) -> Result<()> {
        self.instances.flush(gpu)?;
        self.geometries.flush(gpu)?;
        if let Some(bounds) = &mut self.bounds {
            bounds.flush(gpu)?;
        }
        self.removed.sort_unstable();
        self.removed.dedup();
        let nothing = InstanceRecord::zeroed();
        for index in self.removed.drain(..) {
            let offset = u64::from(index) * size_of::<InstanceRecord>() as u64;
            gpu.patch(self.instance_buffer, offset, bytemuck::bytes_of(&nothing))?;
        }
        gpu.upload_pool()
    }
}

fn sound(part: &thrust_asset::Mesh) -> bool {
    !part.indices.is_empty()
        && part.indices.len().is_multiple_of(3)
        && part
            .indices
            .iter()
            .all(|index| (*index as usize) < part.vertices.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_are_reused_but_old_ids_stay_dead() {
        let mut slots = Slots::new(10, 2);
        let (first, a) = slots.take().unwrap();
        let (_, b) = slots.take().unwrap();
        assert!(slots.take().is_none());
        assert_eq!(
            (slots.find(a), slots.find(b), slots.highest()),
            (Some(0), Some(1), 2)
        );
        slots.give(first);
        assert_eq!((slots.find(a), slots.highest()), (None, 2));
        let (_, c) = slots.take().unwrap();
        assert_eq!((slots.find(a), slots.find(c)), (None, Some(0)));
        assert_ne!(a, c);
        slots.give(1);
        slots.give(0);
        assert_eq!(slots.highest(), 0);
        assert_eq!((slots.find(3), slots.find(10)), (None, None));
    }
}
