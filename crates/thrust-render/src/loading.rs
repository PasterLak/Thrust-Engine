use crate::clusters::{ClusterBuffers, ClusterList, MeshClusters, cluster_meshes};
use crate::decals::Decals;
use crate::guides::{GuideList, Guides, matrix_rows};
use crate::lamps::Lamps;
use crate::live::{Live, LiveBuffers};
use crate::materials::NO_TEXTURE;
use crate::particles::Particles;
use crate::scene::{Instance, Material, Motion, SceneDesc, SceneMesh, SceneStats};
use crate::skins::{Actors, Cast, skins_by_mesh};
use crate::streaming::TextureStreamer;
use crate::tracks::{Lawn, Tracks, pool};
use std::sync::Arc;
use thrust_asset::{AssetStore, Mesh, Vertex};
use thrust_core::bytemuck::{self, Pod, Zeroable};
use thrust_core::math::Vec2;
use thrust_core::{Error, Result};
use thrust_gpu::{BlasGeometry, BlasId, BufferId, BufferKind, Gpu, Uploader};

pub(crate) struct Scene {
    pub geometries: BufferId,
    pub textures: TextureStreamer,
    pub lamps: Lamps,
    pub particles: Particles,
    pub decals: Decals,
    pub snow: u32,
    pub rooms: BufferId,
    pub room_light: BufferId,
    pub kept_light: Option<BufferId>,
    pub room_count: u32,
    pub instances: BufferId,
    pub animated: BufferId,
    pub previous: BufferId,
    pub instance_count: u32,
    pub deforms: BufferId,
    pub deform_groups: Vec<u32>,
    pub flexible: Vec<BlasId>,
    pub poses: Vec<Pose>,
    pub guides: Guides,
    pub actors: Actors,
    pub live: Option<Live>,
    pub tracks: Option<Tracks>,
    pub clusters: Option<ClusterBuffers>,
    pub stats: SceneStats,
}

const KEPT_LIGHT_BYTES: usize = 65_536 * 16;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct GeometryRecord {
    pub vertices: u64,
    pub indices: u64,
    pub material: u32,
    pub earlier: u32,
    pub rest: u64,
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
    transform: [f32; 12],
    blas: u64,
    packed: u32,
    kind: u32,
    motion: [f32; 4],
}

impl InstanceRecord {
    pub fn new(instance: &Instance, blas: u64, first: u32, guide: Option<usize>) -> Self {
        let (kind, mut motion) = instance.motion.record();
        if instance.motion == Motion::Guided {
            motion[0] = guide.unwrap_or(0) as f32;
        }
        Self {
            transform: matrix_rows(&instance.transform),
            blas,
            packed: first | instance.visibility.mask() << 24,
            kind,
            motion,
        }
    }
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
}

#[derive(Default)]
struct Geometry {
    poses: Vec<Pose>,
    records: Vec<GeometryRecord>,
    deforms: Vec<DeformRecord>,
    flexible: Vec<BlasId>,
    parts: Vec<Vec<BlasGeometry>>,
    clusters: ClusterList,
}

pub(crate) const ROOM_GRID: [usize; 3] = [32, 18, 28];
pub(crate) const ROOM_WORDS: usize = ROOM_GRID[0] * ROOM_GRID[1] * ROOM_GRID[2] * 12;
const TLAS_INSTANCE_BYTES: u64 = 64;
const TRANSFORM_BYTES: u64 = 48;

impl Scene {
    pub fn new(gpu: &mut Gpu, desc: &SceneDesc, store: &Arc<AssetStore>, studio: bool) -> Result<Self> {
        let skins = skins_by_mesh(desc)?;
        let clusters = if gpu.caps().mesh_clusters {
            cluster_meshes(desc, studio)?
        } else {
            vec![Vec::new(); desc.meshes.len()]
        };
        let mut uploader = gpu.uploader()?;
        let textures = TextureStreamer::new(gpu, &mut uploader, &desc.materials, store, desc.room.materials)?;
        let mut geometry = Geometry::default();
        let mut first_records = Vec::with_capacity(desc.meshes.len());
        for (index, (mesh, clusters)) in desc.meshes.iter().zip(&clusters).enumerate() {
            let first = geometry.records.len() as u32;
            first_records.push(first);
            geometry
                .clusters
                .add(mesh, &desc.materials, clusters, first, mesh.flexible);
            geometry.upload(gpu, &mut uploader, index, mesh, &desc.materials, clusters)?;
        }
        drop(clusters);
        let mut cast = Cast::default();
        for (index, instance) in desc.instances.iter().enumerate() {
            if let Some(skin) = skins.get(&instance.mesh) {
                let source = (first_records[instance.mesh], &geometry.parts[instance.mesh][..]);
                let first = cast.add(
                    gpu,
                    &mut uploader,
                    desc,
                    [index, *skin],
                    &mut geometry.records,
                    source,
                )?;
                let mesh = &desc.meshes[instance.mesh];
                geometry.clusters.add(mesh, &desc.materials, &[], first, true);
            }
        }
        uploader.finish(gpu)?;
        let blases = geometry.build(gpu, &desc.meshes, |mesh| skins.contains_key(&mesh))?;
        let actors = cast.finish(gpu, desc)?;
        let counts: Vec<_> = desc.meshes.iter().map(triangles).collect();
        let mut instances = Vec::with_capacity(desc.instances.len());
        let mut instanced_triangles = 0;
        let mut guides = GuideList::default();
        let mut lawns = Vec::new();
        let mut extents = vec![None; desc.meshes.len()];
        for instance in &desc.instances {
            instanced_triangles += counts[instance.mesh];
            let guide = (instance.motion == Motion::Guided).then(|| {
                let transform = matrix_rows(&instance.transform);
                guides.add(instances.len(), transform, instance.visibility.mask())
            });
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
                    axis: Vec2::new(transform.matrix3.x_axis.x, transform.matrix3.x_axis.z)
                        .normalize_or(Vec2::X),
                    extent: extent * transform.matrix3.x_axis.length(),
                });
            }
            let (blas, first) = match actors.shape(instances.len()) {
                Some(shape) => shape,
                None => (
                    blases[instance.mesh].ok_or_else(no_shape)?,
                    first_records[instance.mesh],
                ),
            };
            instances.push(InstanceRecord::new(
                instance,
                gpu.blas_address(blas),
                first,
                guide,
            ));
        }
        let placed = instances.len();
        instances.resize(placed + desc.room.instances, InstanceRecord::zeroed());
        let count = instances.len().max(1) as u64;
        let animated = gpu.create_buffer_with(&vec![0; (count * TLAS_INSTANCE_BYTES) as usize])?;
        gpu.create_tlas(animated, instances.len() as u32)?;
        if geometry.deforms.is_empty() {
            geometry.deforms.push(DeformRecord::zeroed());
        }
        let lamps = Lamps::new(gpu, desc, |instance| match actors.shape(instance) {
            Some((_, first)) => first,
            None => first_records[desc.instances[instance].mesh],
        })?;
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
                rest: 0,
            }));
        }
        let tracks = if lawns.is_empty() {
            None
        } else {
            Some(Tracks::new(gpu, lawns, &grass, first)?)
        };
        let parts = geometry.records.len();
        geometry
            .records
            .resize(parts + desc.room.parts, GeometryRecord::zeroed());
        let clusters = std::mem::take(&mut geometry.clusters).upload(gpu, geometry.records.len())?;
        let geometries = gpu.create_buffer_with(bytemuck::cast_slice(&geometry.records))?;
        let instances = gpu.create_buffer_with(bytemuck::cast_slice(&instances))?;
        gpu.close_pool()?;
        let live = if desc.room.is_empty() {
            None
        } else {
            let buffers = LiveBuffers {
                instances,
                geometries,
                bounds: clusters.as_ref().map(|clusters| clusters.meshes),
            };
            let shapes = blases
                .iter()
                .zip(&first_records)
                .map(|(blas, first)| blas.map(|blas| (gpu.blas_address(blas), *first)))
                .collect();
            Some(Live::new(gpu, &desc.room, &buffers, [placed, parts], shapes)?)
        };
        Ok(Self {
            clusters,
            live,
            tracks,
            room_light: gpu.create_buffer_with(bytemuck::cast_slice(room_light))?,
            kept_light: if desc.lamps.is_empty() {
                None
            } else {
                Some(gpu.create_buffer_with(&vec![0; KEPT_LIGHT_BYTES])?)
            },
            room_count: desc.rooms.len() as u32,
            rooms: gpu.create_buffer_with(bytemuck::cast_slice(&rooms))?,
            geometries,
            lamps,
            particles: Particles::new(gpu, &desc.particles)?,
            decals: Decals::new(gpu, desc)?,
            snow: desc.snow.map_or(NO_TEXTURE, |material| material as u32),
            instances,
            animated,
            previous: gpu.create_buffer(count * TRANSFORM_BYTES, BufferKind::Device)?,
            instance_count: placed as u32,
            deform_groups: geometry
                .deforms
                .iter()
                .map(|deform| deform.count.div_ceil(64))
                .collect(),
            deforms: gpu.create_buffer_with(bytemuck::cast_slice(&geometry.deforms))?,
            flexible: geometry.flexible,
            poses: geometry.poses,
            guides: Guides::new(gpu, guides, desc.room.instances)?,
            actors,
            stats: SceneStats {
                unique_triangles: counts.iter().sum(),
                instanced_triangles,
                instances: placed,
                textures: textures.count(),
            },
            textures,
        })
    }
}

impl Scene {
    pub fn active_instances(&self) -> u32 {
        self.live
            .as_ref()
            .map_or(self.instance_count, |live| live.instance_count() as u32)
    }
}

fn no_shape() -> Error {
    Error::new("render.blas", "a mesh has no acceleration structure")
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
                rest: 0,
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
                opaque: source.opaque(),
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
        });
        Ok(())
    }

    fn build(
        &mut self,
        gpu: &mut Gpu,
        meshes: &[SceneMesh],
        skinned: impl Fn(usize) -> bool,
    ) -> Result<Vec<Option<BlasId>>> {
        let mut parts = std::mem::take(&mut self.parts);
        let mut dynamic = Vec::new();
        for (index, (part, mesh)) in parts.iter_mut().zip(meshes).enumerate() {
            if skinned(index) {
                part.clear();
            }
            if mesh.flexible {
                dynamic.push(gpu.create_dynamic_blas(&std::mem::take(part))?);
            }
        }
        parts.retain(|part| !part.is_empty());
        self.flexible.clone_from(&dynamic);
        let mut fixed = gpu.create_blas_batch(&parts)?.into_iter();
        let mut dynamic = dynamic.into_iter();
        meshes
            .iter()
            .enumerate()
            .map(|(index, mesh)| {
                if skinned(index) {
                    return Ok(None);
                }
                let shape = if mesh.flexible {
                    dynamic.next()
                } else {
                    fixed.next()
                };
                shape.ok_or_else(no_shape).map(Some)
            })
            .collect()
    }
}
