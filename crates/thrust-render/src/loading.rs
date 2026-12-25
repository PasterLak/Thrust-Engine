use crate::clusters::{ClusterBuffers, ClusterList, MeshClusters, cluster_meshes};
use crate::crowd::NEUTRAL_TINT;
use crate::guides::{GuideList, Guides, matrix_rows};
use crate::placement::Placement;
use crate::scene::{Material, MaterialFlags, Motion, SceneDesc, SceneMesh, SceneStats, Visibility};
use crate::streaming::TextureStreamer;
use crate::tracks::{Lawn, Tracks, pool};
use std::sync::Arc;
use thrust_asset::{AssetStore, Mesh, Vertex};
use thrust_core::bytemuck::{self, Pod, Zeroable};
use thrust_core::math::Vec2;
use thrust_core::{Error, Result};
use thrust_gpu::{BlasGeometry, BlasId, BufferId, BufferKind, Gpu, Group, Uploader};

pub(crate) struct Scene {
    pub geometries: BufferId,
    pub textures: TextureStreamer,
    pub lights: BufferId,
    pub light_count: u32,
    pub rooms: BufferId,
    pub room_light: BufferId,
    pub room_count: u32,
    pub instances: BufferId,
    pub animated: BufferId,
    pub previous: BufferId,
    pub instance_count: u32,
    pub deforms: BufferId,
    pub deform_groups: Vec<u32>,
    pub flexible: Vec<(usize, BlasId)>,
    pub stirred: Vec<BlasId>,
    pub poses: Vec<Pose>,
    pub guides: Guides,
    pub placement: Placement,
    pub tracks: Option<Tracks>,
    pub clusters: Option<ClusterBuffers>,
    pub stats: SceneStats,
    pub windowed: bool,
    pub group: Group,
}

fn group_failed(gpu: &mut Gpu, error: Error) -> Error {
    let group = gpu.close_group();
    match gpu.release_group(group) {
        Ok(()) => error,
        Err(worse) => worse,
    }
}

pub(crate) fn grouped<T>(gpu: &mut Gpu, make: impl FnOnce(&mut Gpu) -> Result<T>) -> Result<(T, Group)> {
    gpu.open_group();
    match make(gpu) {
        Ok(made) => Ok((made, gpu.close_group())),
        Err(error) => Err(group_failed(gpu, error)),
    }
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct GeometryRecord {
    vertices: u64,
    indices: u64,
    material: u32,
    earlier: u32,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct LightRecord {
    position: [f32; 3],
    radius: f32,
    color: [f32; 3],
    padding: f32,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct RoomRecord {
    origin: [f32; 3],
    sill: f32,
    lamp: [f32; 3],
    glow: f32,
    size: [f32; 3],
    spacing: f32,
    window: [f32; 2],
    light: u32,
    padding: u32,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct InstanceRecord {
    pub transform: [f32; 12],
    pub blas: u64,
    pub packed: u32,
    pub kind: u32,
    pub motion: [f32; 4],
    pub tint: [u8; 4],
    padding: [u32; 3],
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct DeformRecord {
    sources: [u64; 2],
    target: u64,
    count: u32,
    earlier: u32,
}

pub(crate) struct Pose {
    pub mesh: usize,
    pub part: usize,
    pub buffers: [BufferId; 2],
    pub vertices: Vec<Vertex>,
    pub stale: u8,
}

pub(crate) const STALE_FRAMES: u8 = 2;

#[derive(Default)]
struct Geometry {
    poses: Vec<Pose>,
    records: Vec<GeometryRecord>,
    deforms: Vec<DeformRecord>,
    flexible: Vec<(usize, BlasId)>,
    parts: Vec<Vec<BlasGeometry>>,
    clusters: ClusterList,
}

pub(crate) const ROOM_GRID: [usize; 3] = [32, 18, 28];
pub(crate) const ROOM_WORDS: usize = ROOM_GRID[0] * ROOM_GRID[1] * ROOM_GRID[2] * 12;
const TLAS_INSTANCE_BYTES: u64 = 64;
const TRANSFORM_BYTES: u64 = 48;

impl Scene {
    pub fn new(gpu: &mut Gpu, desc: &SceneDesc, store: &Arc<AssetStore>, studio: bool) -> Result<Self> {
        let clusters = if gpu.caps().mesh_shaders {
            cluster_meshes(desc, studio)?
        } else {
            vec![Vec::new(); desc.meshes.len()]
        };
        let mut uploader = gpu.uploader()?;
        let textures = TextureStreamer::new(gpu, &mut uploader, &desc.materials, store)?;
        let mut geometry = Geometry::default();
        let mut first_records = Vec::with_capacity(desc.meshes.len());
        for (index, (mesh, clusters)) in desc.meshes.iter().zip(&clusters).enumerate() {
            let first = geometry.records.len() as u32;
            first_records.push(first);
            geometry.clusters.add(mesh, &desc.materials, clusters, first);
            geometry.upload(gpu, &mut uploader, index, mesh, &desc.materials, clusters)?;
        }
        drop(clusters);
        uploader.finish(gpu)?;
        let blases = geometry.build(gpu, &desc.meshes)?;
        let counts: Vec<_> = desc.meshes.iter().map(triangles).collect();
        let mut instances = Vec::with_capacity(desc.instances.len());
        let mut instanced_triangles = 0;
        let mut guides = GuideList::default();
        let mut lawns = Vec::new();
        let mut extents = vec![None; desc.meshes.len()];
        for (index, instance) in desc.instances.iter().enumerate() {
            instanced_triangles += counts[instance.mesh];
            let transform = matrix_rows(&instance.transform);
            let mask: u32 = match instance.visibility {
                Visibility::Solid => 1,
                Visibility::Shadowless => 2,
                Visibility::RainOnly => 4,
                Visibility::Interior => 8,
                Visibility::Veil => 16,
            };
            let (kind, mut motion) = instance.motion.record();
            if instance.motion == Motion::Guided {
                let shape = [first_records[instance.mesh], mask];
                motion[0] =
                    guides.add(index, transform, shape, gpu.blas_address(blases[instance.mesh])) as f32;
            }
            if matches!(instance.motion, Motion::Grass { .. })
                && let [(_, part)] = &desc.meshes[instance.mesh].parts[..]
            {
                let extent = *extents[instance.mesh].get_or_insert_with(|| spread(part));
                let transform = &instance.transform;
                lawns.push(Lawn {
                    instance: instances.len() as u32,
                    source: first_records[instance.mesh],
                    vertices: part.vertices.len() as u32,
                    triangles: part.triangle_count() as u32,
                    center: Vec2::new(transform.translation.x, transform.translation.z),
                    extent: extent * transform.matrix3.x_axis.length(),
                });
            }
            instances.push(InstanceRecord {
                transform,
                blas: gpu.blas_address(blases[instance.mesh]),
                packed: first_records[instance.mesh] | mask << 24,
                kind,
                motion,
                tint: desc.tints.get(index).copied().unwrap_or(NEUTRAL_TINT),
                padding: [0; 3],
            });
        }
        let still = instances.len();
        let first_member = guides.reserve(desc.crowd);
        instances.extend((0..desc.crowd).map(|member| InstanceRecord {
            kind: 5,
            motion: [(first_member + member) as f32, 0.0, 0.0, 0.0],
            ..InstanceRecord::zeroed()
        }));
        let shapes = blases
            .iter()
            .zip(&first_records)
            .map(|(blas, first)| (gpu.blas_address(*blas), *first))
            .collect();
        let count = instances.len().max(1) as u64;
        let animated = gpu.create_buffer_with(&vec![0; (count * TLAS_INSTANCE_BYTES) as usize])?;
        gpu.create_tlas(animated, instances.len() as u32)?;
        if geometry.deforms.is_empty() {
            geometry.deforms.push(DeformRecord::zeroed());
        }
        let mut lights: Vec<_> = desc
            .lights
            .iter()
            .map(|light| LightRecord {
                position: light.position,
                radius: light.radius,
                color: light.color,
                padding: 0.0,
            })
            .collect();
        let light_count = lights.len() as u32;
        if lights.is_empty() {
            lights.push(LightRecord::zeroed());
        }
        let mut rooms: Vec<_> = desc
            .rooms
            .iter()
            .enumerate()
            .map(|(index, room)| RoomRecord {
                origin: room.origin,
                sill: room.sill,
                lamp: room.lamp,
                glow: room.glow,
                size: room.size,
                spacing: room.spacing,
                window: room.window,
                light: (index * ROOM_WORDS) as u32,
                padding: 0,
            })
            .collect();
        if rooms.is_empty() {
            rooms.push(RoomRecord::zeroed());
        }
        let room_words = rooms.len() * ROOM_WORDS;
        let unlit;
        let room_light = if desc.room_light.len() == room_words {
            &desc.room_light
        } else {
            unlit = vec![0u32; room_words];
            &unlit
        };
        let grass = pool(gpu, &lawns)?;
        let first = geometry.records.len() as u32;
        if let Some(lawn) = lawns.first() {
            let material = geometry.records[lawn.source as usize].material;
            geometry.records.extend(grass.iter().map(|place| GeometryRecord {
                vertices: place.vertices,
                indices: place.indices,
                material,
                earlier: 0,
            }));
        }
        let tracks = if lawns.is_empty() {
            None
        } else {
            Some(Tracks::new(gpu, lawns, &grass, first)?)
        };
        Ok(Self {
            clusters: std::mem::take(&mut geometry.clusters).upload(gpu, geometry.records.len())?,
            tracks,
            room_light: gpu.create_buffer_with(bytemuck::cast_slice(room_light))?,
            room_count: desc.rooms.len() as u32,
            rooms: gpu.create_buffer_with(bytemuck::cast_slice(&rooms))?,
            geometries: gpu.create_buffer_with(bytemuck::cast_slice(&geometry.records))?,
            lights: gpu.create_buffer_with(bytemuck::cast_slice(&lights))?,
            light_count,
            instances: gpu.create_buffer_with(bytemuck::cast_slice(&instances))?,
            animated,
            previous: gpu.create_buffer(count * TRANSFORM_BYTES, BufferKind::Device)?,
            instance_count: instances.len() as u32,
            deform_groups: geometry
                .deforms
                .iter()
                .map(|deform| deform.count.div_ceil(64))
                .collect(),
            deforms: gpu.create_buffer_with(bytemuck::cast_slice(&geometry.deforms))?,
            stirred: Vec::with_capacity(geometry.flexible.len()),
            flexible: geometry.flexible,
            poses: geometry.poses,
            guides: Guides::new(gpu, guides, shapes)?,
            windowed: MaterialFlags::needs(desc).contains(MaterialFlags::WINDOW),
            group: Group::default(),
            stats: SceneStats {
                unique_triangles: counts.iter().sum(),
                instanced_triangles,
                instances: instances.len(),
                textures: textures.count(),
            },
            textures,
            placement: Placement::new({
                instances.truncate(still);
                instances.shrink_to_fit();
                instances
            }),
        })
    }
}

impl Scene {
    pub fn stir(&mut self, gpu: &mut Gpu) -> Result<()> {
        self.stirred.clear();
        for pose in &mut self.poses {
            if pose.stale > 0 {
                let target = pose.buffers[gpu.frame_slot()];
                gpu.write(target, 0, bytemuck::cast_slice(&pose.vertices))?;
            }
        }
        let mut poses = self.poses.iter().peekable();
        for (mesh, shape) in &self.flexible {
            let mut stale = false;
            while let Some(pose) = poses.next_if(|pose| pose.mesh <= *mesh) {
                stale |= pose.stale > 0;
            }
            if stale {
                self.stirred.push(*shape);
            }
        }
        Ok(())
    }

    pub fn settle(&mut self) {
        for pose in &mut self.poses {
            pose.stale = pose.stale.saturating_sub(1);
        }
    }

    pub fn release(mut self, gpu: &mut Gpu) -> Result<()> {
        self.textures.release(gpu);
        gpu.release_group(std::mem::take(&mut self.group))
    }
}

fn spread(part: &Mesh) -> f32 {
    part.vertices
        .iter()
        .map(|vertex| vertex.position[0].abs().max(vertex.position[2].abs()))
        .fold(0.0, f32::max)
}

fn triangles(mesh: &SceneMesh) -> usize {
    mesh.parts.iter().map(|(_, part)| part.triangle_count()).sum()
}

impl Geometry {
    fn upload(
        &mut self,
        gpu: &mut Gpu,
        uploader: &mut Uploader,
        index: usize,
        mesh: &SceneMesh,
        materials: &[Material],
        clusters: &MeshClusters,
    ) -> Result<()> {
        if mesh.parts.is_empty() {
            return Err(Error::new("render.empty_mesh", "a mesh needs at least one part"));
        }
        let positions = |part: &Mesh| -> Vec<[f32; 3]> {
            let vertices = if mesh.flexible { &part.vertices[..] } else { &[] };
            vertices.iter().map(|vertex| vertex.position).collect()
        };
        let earlier: Vec<_> = mesh.parts.iter().map(|(_, part)| positions(part)).collect();
        let mut slices: Vec<&[u8]> = Vec::with_capacity(mesh.parts.len() * 3);
        for (order, ((_, part), earlier)) in mesh.parts.iter().zip(&earlier).enumerate() {
            let indices = clusters.get(order).map_or(&part.indices, |built| &built.indices);
            slices.push(bytemuck::cast_slice(&part.vertices));
            slices.push(bytemuck::cast_slice(indices));
            slices.push(bytemuck::cast_slice(earlier));
        }
        let buffer = uploader.buffer(gpu, &slices)?;
        let base = gpu.address(buffer)?;
        let mut vertices = 0;
        let mut geometry = Vec::with_capacity(mesh.parts.len());
        for (order, ((material, part), sizes)) in mesh.parts.iter().zip(slices.chunks(3)).enumerate() {
            let indices = vertices + sizes[0].len() as u64;
            let next = indices + sizes[1].len() as u64;
            let earlier = if mesh.flexible {
                (next - vertices) as u32
            } else {
                0
            };
            if mesh.flexible {
                self.add_pose(gpu, [index, order], part, base + vertices, earlier)?;
            }
            self.records.push(GeometryRecord {
                vertices: base + vertices,
                indices: base + indices,
                material: *material as u32,
                earlier,
            });
            let source = &materials[*material];
            geometry.push(BlasGeometry {
                vertices: buffer,
                vertex_offset: vertices,
                vertex_stride: size_of::<Vertex>() as u64,
                vertex_count: part.vertices.len() as u32,
                indices: buffer,
                index_offset: indices,
                index_count: part.indices.len() as u32,
                opaque: !source.cutout
                    && !source.flags.sieved()
                    && !source.flags.contains(MaterialFlags::DRIP),
            });
            vertices = next + sizes[2].len() as u64;
        }
        self.parts.push(geometry);
        Ok(())
    }

    fn add_pose(
        &mut self,
        gpu: &mut Gpu,
        [mesh, order]: [usize; 2],
        part: &Mesh,
        target: u64,
        earlier: u32,
    ) -> Result<()> {
        let size = size_of_val(part.vertices.as_slice()) as u64;
        let buffers = [
            gpu.create_buffer(size, BufferKind::Upload)?,
            gpu.create_buffer(size, BufferKind::Upload)?,
        ];
        self.deforms.push(DeformRecord {
            sources: [gpu.address(buffers[0])?, gpu.address(buffers[1])?],
            target,
            count: part.vertices.len() as u32,
            earlier,
        });
        self.poses.push(Pose {
            mesh,
            part: order,
            buffers,
            vertices: part.vertices.clone(),
            stale: STALE_FRAMES,
        });
        Ok(())
    }

    fn build(&mut self, gpu: &mut Gpu, meshes: &[SceneMesh]) -> Result<Vec<BlasId>> {
        let mut parts = std::mem::take(&mut self.parts);
        let mut dynamic = Vec::new();
        for (part, mesh) in parts.iter_mut().zip(meshes) {
            if mesh.flexible {
                dynamic.push(gpu.create_dynamic_blas(&std::mem::take(part))?);
            }
        }
        parts.retain(|part| !part.is_empty());
        let places = meshes.iter().enumerate().filter(|(_, mesh)| mesh.flexible);
        self.flexible = places
            .map(|(index, _)| index)
            .zip(dynamic.iter().copied())
            .collect();
        let mut fixed = gpu.create_blas_batch(&parts)?.into_iter();
        let mut dynamic = dynamic.into_iter();
        let missing = || Error::new("render.blas", "a mesh has no acceleration structure");
        meshes
            .iter()
            .map(|mesh| {
                if mesh.flexible {
                    dynamic.next()
                } else {
                    fixed.next()
                }
                .ok_or_else(missing)
            })
            .collect()
    }
}
