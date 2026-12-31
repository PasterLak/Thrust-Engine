use crate::clusters::{ClusterBuffers, cluster_meshes};
use crate::crowd::NEUTRAL_TINT;
use crate::decals::Decals;
use crate::dresses::Dresses;
use crate::geometry::{Geometry, no_shape};
use crate::guides::{GuideList, Guides, matrix_rows};
use crate::lamps::Lamps;
use crate::live::{Live, LiveBuffers};
use crate::materials::NO_TEXTURE;
use crate::particle_extras::{self, Extras};
use crate::particles::Particles;
use crate::place::Place;
use crate::placement::Placement;
use crate::scene::{Instance, Material, MaterialFlags, Motion, SceneDesc, SceneMesh, SceneStats};
use crate::skins::{Actors, Cast, skins_by_mesh};
use crate::soil::Soil;
use crate::streaming::TextureStreamer;
use crate::tracks::{Lawn, Tracks, pool};
use crate::twins::shared;
use std::iter::repeat_n;
use std::sync::Arc;
use thrust_asset::{AssetStore, Mesh, Vertex};
use thrust_core::bytemuck::{self, Pod, Zeroable};
use thrust_core::math::Vec2;
use thrust_core::{Error, Result};
use thrust_gpu::{BlasId, BufferId, BufferKind, Gpu};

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
    pub flexible: Vec<(usize, BlasId)>,
    pub stirred: Vec<BlasId>,
    pub reshaped: Vec<BlasId>,
    pub poses: Vec<Pose>,
    pub guides: Guides,
    pub placement: Placement,
    pub actors: Actors,
    pub first_guise: usize,
    pub live: Option<Live>,
    pub soil: Option<Soil>,
    pub dresses: Option<Dresses>,
    pub tracks: Option<Tracks>,
    pub clusters: Option<ClusterBuffers>,
    pub stats: SceneStats,
    pub windowed: bool,
    pub rayless: bool,
}

const STAGING_BYTES: [u64; 2] = [6 << 20, 12 << 20];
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
    pub transform: [f32; 12],
    pub blas: u64,
    pub packed: u32,
    pub kind: u32,
    pub motion: [f32; 4],
    pub tint: [u8; 4],
    pub padding: [u32; 3],
}

impl InstanceRecord {
    pub fn new(instance: &Instance, (blas, first): (u64, u32), guide: Option<usize>) -> Self {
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
            tint: NEUTRAL_TINT,
            padding: [0; 3],
        }
    }
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct DeformRecord {
    pub sources: [u64; 2],
    pub target: u64,
    pub count: u32,
    pub earlier: u32,
}

pub(crate) struct Pose {
    pub mesh: usize,
    pub part: usize,
    pub buffers: [BufferId; 2],
    pub vertices: Vec<Vertex>,
    pub stale: u8,
    pub reshaped: bool,
}

pub(crate) const STALE_FRAMES: u8 = 2;

pub(crate) const ROOM_GRID: [usize; 3] = [32, 18, 28];
pub(crate) const ROOM_WORDS: usize = ROOM_GRID[0] * ROOM_GRID[1] * ROOM_GRID[2] * 12;
const TLAS_INSTANCE_BYTES: u64 = 64;
const TRANSFORM_BYTES: u64 = 48;

impl Scene {
    pub fn new(gpu: &mut Gpu, desc: &SceneDesc, store: &Arc<AssetStore>, place: Place) -> Result<Self> {
        let skins = skins_by_mesh(desc)?;
        let clusters = if gpu.caps().mesh_shaders {
            cluster_meshes(desc, place, gpu.caps().rays)?
        } else {
            vec![Vec::new(); desc.meshes.len()]
        };
        let guises = desc
            .guises
            .iter()
            .flat_map(|room| repeat_n(room.mesh, room.count));
        let (textures, mut geometry, first_records, cast) = gpu.upload(|gpu, uploader| {
            let mut materials = desc.materials.clone();
            if desc.ground_patches > 0 {
                materials.push(Material {
                    flags: MaterialFlags::SOIL,
                    ..Material::default()
                });
            }
            let textures = TextureStreamer::new(
                gpu,
                uploader,
                &materials,
                store,
                desc.room.materials,
                STAGING_BYTES[usize::from(desc.fine_textures)],
                desc.page_megabytes,
            )?;
            let mut geometry = Geometry {
                twins: shared(desc, &clusters, |mesh| skins.contains_key(&mesh)),
                ..Geometry::default()
            };
            geometry.clusters.sifts_glass = !gpu.caps().rays;
            let mut first_records = Vec::with_capacity(desc.meshes.len());
            for (index, (mesh, clusters)) in desc.meshes.iter().zip(&clusters).enumerate() {
                let first = geometry.records.len() as u32;
                first_records.push(first);
                let reach = desc.reaches.get(index).copied().unwrap_or(0.0);
                let bends = mesh.flexible.then_some(reach);
                geometry
                    .clusters
                    .add(mesh, &desc.materials, clusters, first, bends);
                if let Some(twin) = geometry.twins[index] {
                    geometry.borrow(first_records[twin] as usize, mesh);
                } else {
                    geometry.upload(gpu, uploader, index, mesh, &desc.materials, clusters)?;
                }
            }
            drop(clusters);
            let mut cast = Cast::default();
            let worn = desc.instances.iter().map(|instance| instance.mesh);
            for (index, mesh) in worn.chain(guises.clone()).enumerate() {
                let Some(skin) = skins.get(&mesh.0) else {
                    if index < desc.instances.len() {
                        continue;
                    }
                    return Err(Error::new(
                        "render.skin",
                        format!("a guise needs a skin for mesh {mesh}"),
                    ));
                };
                let source = (first_records[mesh.0], &geometry.parts[mesh.0][..]);
                let first = cast.add(gpu, uploader, desc, [index, *skin], &mut geometry.records, source)?;
                let list = &mut geometry.clusters;
                if gpu.caps().rays {
                    list.add(&desc.meshes[mesh.0], &desc.materials, &[], first, Some(0.0));
                } else {
                    list.wear(first_records[mesh.0], first);
                }
            }
            Ok((textures, geometry, first_records, cast))
        })?;
        let blases = geometry.build(gpu, &desc.meshes, |mesh| skins.contains_key(&mesh))?;
        let actors = cast.finish(gpu, desc)?;
        let still = desc.instances.len();
        let guises: Vec<_> = (still..still + guises.count())
            .filter_map(|index| actors.shape(index))
            .map(|(blas, first)| (gpu.blas_address(blas), first))
            .collect();
        let counts: Vec<_> = desc.meshes.iter().map(triangles).collect();
        let mut instances = Vec::with_capacity(desc.instances.len());
        let mut instanced_triangles = 0;
        let mut guides = GuideList::default();
        let mut lawns = Vec::new();
        let mut extents = vec![None; desc.meshes.len()];
        for (index, instance) in desc.instances.iter().enumerate() {
            instanced_triangles += counts[instance.mesh.0];
            let shape = match actors.shape(index) {
                Some(shape) => shape,
                None => (
                    blases[instance.mesh.0].ok_or_else(no_shape)?,
                    first_records[instance.mesh.0],
                ),
            };
            let shape = (gpu.blas_address(shape.0), shape.1);
            let guide = (instance.motion == Motion::Guided).then(|| {
                let transform = matrix_rows(&instance.transform);
                guides.add(index, transform, shape, instance.visibility.mask())
            });
            if matches!(instance.motion, Motion::Grass { .. })
                && let [(_, part)] = &desc.meshes[instance.mesh.0].parts[..]
            {
                let extent = *extents[instance.mesh.0].get_or_insert_with(|| spread(part));
                let transform = &instance.transform;
                lawns.push(Lawn {
                    instance: instances.len() as u32,
                    source: first_records[instance.mesh.0],
                    vertices: part.vertices.len() as u32,
                    triangles: part.triangle_count() as u32,
                    center: Vec2::new(transform.translation.x, transform.translation.z),
                    axis: Vec2::new(transform.matrix3.x_axis.x, transform.matrix3.x_axis.z)
                        .normalize_or(Vec2::X),
                    extent: extent * transform.matrix3.x_axis.length(),
                });
            }
            instances.push(InstanceRecord {
                tint: desc.tints.get(index).copied().unwrap_or(NEUTRAL_TINT),
                ..InstanceRecord::new(instance, shape, guide)
            });
        }
        let models = particle_extras::reserve(desc, &mut instances);
        let first_member = guides.len() + desc.room.instances;
        instances.extend(
            (0..desc.ground_patches + desc.crowd).map(|member| InstanceRecord {
                kind: 5,
                motion: [(first_member + member) as f32, 0.0, 0.0, 0.0],
                ..InstanceRecord::zeroed()
            }),
        );
        let placed = instances.len();
        instances.resize(placed + desc.room.instances, InstanceRecord::zeroed());
        let shapes: Vec<_> = blases
            .iter()
            .zip(&first_records)
            .map(|(blas, first)| blas.map(|blas| (gpu.blas_address(blas), *first)))
            .collect();
        let count = instances.len().max(1) as u64;
        let animated = gpu.create_buffer_with(&vec![0; (count * TLAS_INSTANCE_BYTES) as usize])?;
        gpu.create_tlas(animated, instances.len() as u32)?;
        if geometry.deforms.is_empty() {
            geometry.deforms.push(DeformRecord::zeroed());
        }
        let lamps = Lamps::new(gpu, desc, |instance| match actors.shape(instance) {
            Some((_, first)) => first,
            None => first_records[desc.instances[instance].mesh.0],
        })?;
        let extras = Extras::new(gpu, desc, &lamps)?;
        let reaches = desc.meshes.iter().map(particle_extras::reach_of).collect();
        let particles = Particles::new(gpu, &desc.particles, extras, reaches, |mesh| {
            shapes.get(mesh).copied().flatten()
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
        let soil = match desc.ground_patches {
            0 => None,
            room => Some(Soil::new(
                gpu,
                room,
                first_member,
                desc.materials.len(),
                &mut geometry.records,
            )?),
        };
        let parts = geometry.records.len();
        geometry
            .records
            .resize(parts + desc.room.parts, GeometryRecord::zeroed());
        let places = desc.instances.iter().enumerate();
        let places = places.map(|(index, instance)| {
            actors
                .shape(index)
                .map_or(first_records[instance.mesh.0], |own| own.1)
        });
        let places = places.chain(guises.iter().map(|own| own.1));
        let list = std::mem::take(&mut geometry.clusters);
        let clusters = list.upload(gpu, geometry.records.len(), places, desc.crowd + models)?;
        let geometries = gpu.create_buffer_with(bytemuck::cast_slice(&geometry.records))?;
        let records = gpu.create_buffer_with(bytemuck::cast_slice(&instances))?;
        instances.truncate(still);
        instances.shrink_to_fit();
        let (placement, instances) = (Placement::new(instances), records);
        gpu.close_pool()?;
        let live = if desc.room.is_empty() {
            None
        } else {
            let buffers = LiveBuffers {
                instances,
                geometries,
                bounds: clusters.as_ref().map(|clusters| clusters.meshes),
            };
            Some(Live::new(
                gpu,
                &desc.room,
                &buffers,
                [placed, parts],
                shapes.clone(),
            )?)
        };
        Ok(Self {
            clusters,
            live,
            tracks,
            room_light: gpu.create_buffer_with(bytemuck::cast_slice(room_light))?,
            kept_light: if place != Place::World {
                None
            } else {
                Some(gpu.create_buffer_with(&vec![0; KEPT_LIGHT_BYTES])?)
            },
            room_count: desc.rooms.len() as u32,
            rooms: gpu.create_buffer_with(bytemuck::cast_slice(&rooms))?,
            geometries,
            lamps,
            particles,
            decals: Decals::new(gpu, desc)?,
            snow: desc.snow.map_or(NO_TEXTURE, |material| material.0 as u32),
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
            stirred: Vec::with_capacity(geometry.flexible.len()),
            reshaped: Vec::with_capacity(geometry.flexible.len()),
            flexible: geometry.flexible,
            poses: geometry.poses,
            guides: Guides::new(
                gpu,
                guides,
                [desc.room.instances, desc.ground_patches, desc.crowd],
                (shapes, guises),
            )?,
            soil,
            dresses: None,
            actors,
            first_guise: still,
            rayless: !gpu.caps().rays,
            windowed: MaterialFlags::needs(desc).contains(MaterialFlags::WINDOW),
            stats: SceneStats {
                unique_triangles: counts.iter().sum(),
                instanced_triangles,
                instances: placed,
                textures: textures.count(),
            },
            textures,
            placement,
        })
    }
}

impl Scene {
    pub fn rasterizes(&self) -> bool {
        let plain = self.actors.is_empty() && !self.textures.glassy();
        let still = self.live.is_none() && self.soil.is_none();
        still && (plain || self.rayless) && self.clusters.is_some()
    }

    pub fn active_instances(&self) -> u32 {
        self.live
            .as_ref()
            .map_or(self.instance_count - self.guides.unused() as u32, |live| {
                live.instance_count() as u32
            })
    }

    pub fn stir(&mut self, gpu: &mut Gpu) -> Result<()> {
        self.stirred.clear();
        self.reshaped.clear();
        for pose in &mut self.poses {
            if pose.stale > 0 {
                let target = pose.buffers[gpu.frame_slot()];
                gpu.write(target, 0, bytemuck::cast_slice(&pose.vertices))?;
            }
        }
        let mut poses = self.poses.iter().peekable();
        for (mesh, shape) in &self.flexible {
            let (mut stale, mut reshaped) = (false, false);
            while let Some(pose) = poses.next_if(|pose| pose.mesh <= *mesh) {
                stale |= pose.stale > 0;
                reshaped |= pose.reshaped;
            }
            if stale && reshaped {
                self.reshaped.push(*shape);
            } else if stale {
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
