use crate::place::Place;
use crate::scene::{Material, MaterialFlags, SceneDesc, SceneMesh, Visibility};
use thrust_asset::{Clusters, Paint, Vertex, add_coarse, bounding_sphere, build_clusters};
use thrust_core::bytemuck::{self, Pod, Zeroable};
use thrust_core::math::Vec4;
use thrust_core::{Error, Result, parallel};
use thrust_gpu::{BufferId, BufferKind, Gpu};

const MOST_LISTED: u64 = 1 << 20;
const SHARED_LIMIT: u32 = 1 << 17;
const REFERENCE_BYTES: u64 = 8;
const PYRAMID_TEXELS: u64 = 174_720;
const CLOSENESS_CELLS: u64 = 10_922;
const FLEXIBLE_REACH: f32 = 3.0;
const DRAW_ROW: u32 = 256;
const DRIPS: u32 = 1;
const UNBOUNDED: u32 = 2;
const BENDS: u32 = 4;
const CUTOUT: u32 = 1 << 31;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct ClusterRecord {
    center: [f32; 3],
    radius: f32,
    geometry: u32,
    first_triangle: u32,
    first_word: u32,
    counts: u32,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct MeshRecord {
    pub center: [f32; 3],
    pub radius: f32,
    pub first_cluster: u32,
    pub cluster_count: u32,
    pub triangles: u32,
    pub traits: u32,
    pub coarse_cluster: u32,
    pub coarse_count: u32,
    pub far_cluster: u32,
    pub far_count: u32,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct RasterHead {
    first_groups: [u32; 3],
    second_groups: [u32; 3],
    draws: [[u32; 3]; 4],
    candidate_count: u32,
    waiting_count: u32,
    drawn: [u32; 2],
    drawn_before: [u32; 2],
    limit: u32,
    fine_count: u32,
    addresses: [u64; 8],
}

pub(crate) type MeshClusters = Vec<Clusters>;

#[derive(Default)]
pub(crate) struct ClusterList {
    clusters: Vec<ClusterRecord>,
    meshes: Vec<MeshRecord>,
    words: Vec<u32>,
    pub sifts_glass: bool,
}

pub(crate) struct ClusterBuffers {
    pub work: BufferId,
    pub meshes: BufferId,
    head: RasterHead,
}

fn drawable(mesh: &SceneMesh, materials: &[Material], place: Place) -> bool {
    mesh.parts.iter().all(|(material, _)| {
        let material = &materials[material.0];
        match place {
            Place::World => !material.flags.sieved(),
            Place::Studio => !material.flags.sieved() && !material.cutout,
            Place::Rooms => true,
        }
    })
}

fn tested(material: &Material) -> bool {
    let thin = [MaterialFlags::PANE, MaterialFlags::FLAME];
    material.cutout || thin.iter().any(|flag| material.flags.contains(*flag))
}

fn painted_color(vertex: &Vertex) -> Vec4 {
    let [color, rest] = vertex.uv.map(|packed| packed as u32);
    let channel = |word: u32, shift: u32| (word >> shift & 255) as f32 / 255.0;
    Vec4::new(
        channel(color, 0),
        channel(color, 8),
        channel(color, 16),
        channel(rest, 0),
    )
}

pub(crate) fn cluster_meshes(desc: &SceneDesc, place: Place, rays: bool) -> Result<Vec<MeshClusters>> {
    let mut seen = vec![desc.crowd > 0; desc.meshes.len()];
    for instance in &desc.instances {
        seen[instance.mesh.0] |= !matches!(instance.visibility, Visibility::Interior | Visibility::Veil);
    }
    for skin in &desc.skins {
        if let Some(seen) = seen.get_mut(skin.mesh.0) {
            *seen = !rays;
        }
    }
    let jobs: Vec<_> = desc.meshes.iter().zip(seen).collect();
    parallel::map(&jobs, |(mesh, seen)| {
        if !seen || !drawable(mesh, &desc.materials, place) {
            return Ok(Vec::new());
        }
        let parts: Option<Vec<_>> = mesh
            .parts
            .iter()
            .map(|(material, part)| {
                let mut built = build_clusters(part)?;
                let material = &desc.materials[material.0];
                if !material.cutout {
                    let painted = material.flags.contains(MaterialFlags::PAINTED);
                    add_coarse(part, &mut built, painted.then_some(painted_color as Paint));
                }
                Some(built)
            })
            .collect();
        Ok(parts.unwrap_or_default())
    })
}

impl ClusterList {
    pub fn add(
        &mut self,
        mesh: &SceneMesh,
        materials: &[Material],
        built: &[Clusters],
        geometry: u32,
        bends: Option<f32>,
    ) {
        self.meshes.resize(geometry as usize, MeshRecord::zeroed());
        let vertices = mesh.parts.iter().flat_map(|(_, part)| &part.vertices);
        let (center, radius) = bounding_sphere(vertices);
        let slack = match bends {
            None => 0.0,
            Some(reach) if reach > 0.0 => reach,
            Some(_) => radius * (FLEXIBLE_REACH - 1.0),
        };
        let radius = radius + slack;
        let drips = |material: usize| materials[material].flags.contains(MaterialFlags::DRIP);
        let bases: Vec<_> = built
            .iter()
            .map(|clusters| {
                let base = self.words.len() as u32;
                self.words.extend_from_slice(&clusters.words);
                base
            })
            .collect();
        let mut push = |level: usize| {
            let first = self.clusters.len() as u32;
            let parts = (geometry..).zip(&mesh.parts).zip(built.iter().zip(&bases));
            for ((part, (material, _)), (clusters, base)) in parts {
                if drips(material.0) {
                    continue;
                }
                let material = &materials[material.0];
                let sifted = self.sifts_glass && material.flags.contains(MaterialFlags::GLASS);
                let cutout = if sifted || tested(material) { CUTOUT } else { 0 };
                let (whole, reduced) = clusters.clusters.split_at(clusters.coarse);
                let (coarse, far) = reduced.split_at(clusters.far - clusters.coarse);
                let levels = [whole, coarse, far];
                let fitting = levels[..=level].iter().rfind(|list| !list.is_empty());
                let chosen = *fitting.unwrap_or(&whole);
                self.clusters.extend(chosen.iter().map(|cluster| ClusterRecord {
                    center: cluster.center.to_array(),
                    radius: cluster.radius + slack,
                    geometry: part | cutout,
                    first_triangle: cluster.first_triangle,
                    first_word: base + cluster.first_word,
                    counts: cluster.vertices | cluster.triangles << 16,
                }));
            }
            [first, self.clusters.len() as u32 - first]
        };
        let [first_cluster, cluster_count] = push(0);
        let reduced = built
            .iter()
            .any(|clusters| clusters.coarse < clusters.clusters.len());
        let [coarse_cluster, coarse_count] = if reduced {
            push(1)
        } else {
            [first_cluster, cluster_count]
        };
        let distant = built
            .iter()
            .any(|clusters| clusters.far < clusters.clusters.len());
        let [far_cluster, far_count] = if distant {
            push(2)
        } else {
            [coarse_cluster, coarse_count]
        };
        self.meshes.push(MeshRecord {
            center: center.to_array(),
            radius,
            first_cluster,
            cluster_count,
            coarse_cluster,
            coarse_count,
            far_cluster,
            far_count,
            triangles: mesh
                .parts
                .iter()
                .map(|(_, part)| part.triangle_count() as u32)
                .sum(),
            traits: if mesh.parts.iter().any(|(material, _)| drips(material.0)) {
                DRIPS
            } else {
                0
            } | if bends.is_some_and(|reach| reach <= 0.0) {
                UNBOUNDED
            } else {
                0
            } | if bends.is_some() { BENDS } else { 0 },
        });
    }

    pub fn wear(&mut self, source: u32, geometry: u32) {
        let mesh = self.meshes[source as usize];
        let slack = mesh.radius * (FLEXIBLE_REACH - 1.0);
        let mut copy = |first: u32, count: u32| {
            let start = self.clusters.len() as u32;
            for index in first..first + count {
                let cluster = self.clusters[index as usize];
                self.clusters.push(ClusterRecord {
                    radius: cluster.radius + slack,
                    geometry: cluster.geometry - source + geometry,
                    ..cluster
                });
            }
            start
        };
        let first_cluster = copy(mesh.first_cluster, mesh.cluster_count);
        let coarse_cluster = if mesh.coarse_cluster == mesh.first_cluster {
            first_cluster
        } else {
            copy(mesh.coarse_cluster, mesh.coarse_count)
        };
        let far_cluster = if mesh.far_cluster == mesh.coarse_cluster {
            coarse_cluster
        } else {
            copy(mesh.far_cluster, mesh.far_count)
        };
        self.meshes.resize(geometry as usize, MeshRecord::zeroed());
        self.meshes.push(MeshRecord {
            radius: mesh.radius + slack,
            first_cluster,
            coarse_cluster,
            far_cluster,
            traits: mesh.traits | UNBOUNDED | BENDS,
            ..mesh
        });
    }

    fn wanted(&self, places: impl Iterator<Item = u32>, crowd: usize) -> u64 {
        let count = |place: u32| u64::from(self.meshes[place as usize].cluster_count);
        let largest = self.meshes.iter().map(|mesh| mesh.cluster_count).max();
        let all = places.map(count).sum::<u64>() + crowd as u64 * u64::from(largest.unwrap_or(0));
        all.next_power_of_two()
            .clamp(u64::from(SHARED_LIMIT), MOST_LISTED)
    }

    pub fn upload(
        mut self,
        gpu: &mut Gpu,
        geometries: usize,
        places: impl Iterator<Item = u32>,
        crowd: usize,
    ) -> Result<Option<ClusterBuffers>> {
        if self.clusters.is_empty() {
            return Ok(None);
        }
        if u32::try_from(self.words.len()).is_err() {
            return Err(Error::new("render.clusters", "too many clusters"));
        }
        self.meshes.resize(geometries, MeshRecord::zeroed());
        let limit = self.wanted(places, crowd);
        let mut store = |bytes: &[u8]| {
            let buffer = gpu.create_buffer_with(bytes)?;
            gpu.address(buffer)
        };
        let clusters = store(bytemuck::cast_slice(&self.clusters))?;
        let words = store(bytemuck::cast_slice(&self.words))?;
        let mesh_records = gpu.create_buffer_with(bytemuck::cast_slice(&self.meshes))?;
        let meshes = gpu.address(mesh_records)?;
        let head_bytes = size_of::<RasterHead>() as u64;
        let list_bytes = limit * REFERENCE_BYTES;
        let size = head_bytes + list_bytes * 3 + PYRAMID_TEXELS * 4 + CLOSENESS_CELLS * 4;
        let work = gpu.create_buffer(size, BufferKind::Device)?;
        let lists = gpu.address(work)? + head_bytes;
        let list = |index: u64| lists + list_bytes * index;
        Ok(Some(ClusterBuffers {
            work,
            meshes: mesh_records,
            head: RasterHead {
                first_groups: [0, 1, 1],
                second_groups: [0, 1, 1],
                draws: [[DRAW_ROW, 0, 1]; 4],
                limit: limit as u32,
                addresses: [
                    clusters,
                    meshes,
                    words,
                    list(0),
                    list(1),
                    list(2),
                    list(3),
                    list(3) + PYRAMID_TEXELS * 4,
                ],
                ..RasterHead::zeroed()
            },
        }))
    }
}

impl ClusterBuffers {
    pub const SECOND_GROUPS: u64 = 12;

    pub fn draws(phase: u32) -> [u64; 2] {
        let first = 24 + u64::from(phase) * 24;
        [first, first + 12]
    }

    pub fn closeness(&self) -> [u64; 2] {
        let lists = u64::from(self.head.limit) * REFERENCE_BYTES * 3;
        let start = size_of::<RasterHead>() as u64 + lists + PYRAMID_TEXELS * 4;
        [start, CLOSENESS_CELLS * 4]
    }

    pub fn head(&self, alone: bool) -> RasterHead {
        RasterHead {
            limit: if alone { self.head.limit } else { SHARED_LIMIT },
            ..self.head
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argument_offsets_match_the_head() {
        assert_eq!(
            std::mem::offset_of!(RasterHead, second_groups) as u64,
            ClusterBuffers::SECOND_GROUPS
        );
        let draws = std::mem::offset_of!(RasterHead, draws) as u64;
        assert_eq!(ClusterBuffers::draws(0), [draws, draws + 12]);
        assert_eq!(ClusterBuffers::draws(1), [draws + 24, draws + 36]);
        let levels = (0..6).map(|level| (512u64 >> level) * (256 >> level));
        assert_eq!(levels.sum::<u64>(), PYRAMID_TEXELS);
        let cells = (0..7).map(|level| (128u64 >> level) * (64 >> level));
        assert_eq!(cells.sum::<u64>(), CLOSENESS_CELLS);
    }
}
