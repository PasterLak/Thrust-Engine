use crate::repaint::{Paint, keep_colors};
#[cfg(target_family = "wasm")]
use crate::without_meshopt as meshopt;
use crate::{Mesh, Vertex};
use thrust_core::math::Vec3;

const MOST_VERTICES: usize = 64;
const MOST_TRIANGLES: usize = 124;
const COARSE_SHARE: usize = 8;
const FAR_SHARE: usize = 64;
const COARSE_LEAST: usize = 64;
const WORTH_REDUCING: usize = 160;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cluster {
    pub center: Vec3,
    pub radius: f32,
    pub first_triangle: u32,
    pub triangles: u32,
    pub vertices: u32,
    pub first_word: u32,
}

#[derive(Clone, Default)]
pub struct Clusters {
    pub clusters: Vec<Cluster>,
    pub indices: Vec<u32>,
    pub words: Vec<u32>,
    pub coarse: usize,
    pub far: usize,
}

fn sphere(points: impl Iterator<Item = Vec3> + Clone) -> (Vec3, f32) {
    let (low, high) = points
        .clone()
        .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(low, high), point| {
            (low.min(point), high.max(point))
        });
    let center = (low + high) * 0.5;
    let radius = points.map(|point| point.distance(center)).fold(0.0, f32::max);
    (center, radius * 1.0001)
}

pub fn bounding_sphere<'a>(vertices: impl Iterator<Item = &'a Vertex> + Clone) -> (Vec3, f32) {
    sphere(vertices.map(|vertex| Vec3::from(vertex.position)))
}

fn pack_words(corners: &[u16], triangles: &[u8], words: &mut Vec<u32>) {
    words.extend(
        corners
            .chunks(2)
            .map(|pair| u32::from(pair[0]) | u32::from(pair.get(1).copied().unwrap_or(0)) << 16),
    );
    words.extend(triangles.chunks(4).map(|bytes| {
        bytes
            .iter()
            .enumerate()
            .fold(0, |word, (index, byte)| word | u32::from(*byte) << (index * 8))
    }));
}

pub fn build_clusters(mesh: &Mesh) -> Option<Clusters> {
    mesh.check().ok()?;
    let bytes = bytemuck::cast_slice(&mesh.vertices);
    let positions = meshopt::VertexDataAdapter::new(bytes, size_of::<Vertex>(), 0).ok()?;
    let mut result = Clusters {
        indices: Vec::with_capacity(mesh.indices.len()),
        ..Clusters::default()
    };
    append(mesh, &mesh.indices, &positions, &mut result);
    result.coarse = result.clusters.len();
    result.far = result.coarse;
    (result.indices.len() == mesh.indices.len()).then_some(result)
}

pub fn add_coarse(mesh: &Mesh, clusters: &mut Clusters, paint: Option<Paint>) {
    let bytes = bytemuck::cast_slice(&mesh.vertices);
    if mesh.triangle_count() < WORTH_REDUCING
        || clusters.coarse != clusters.clusters.len()
        || mesh.check().is_err()
    {
        return;
    }
    let Ok(positions) = meshopt::VertexDataAdapter::new(bytes, size_of::<Vertex>(), 0) else {
        return;
    };
    let reduce = |share: usize, most: usize| {
        let target = (mesh.triangle_count() / share).max(COARSE_LEAST) * 3;
        let indices = meshopt::simplify_sloppy(&mesh.indices, &positions, target, 1.0, None);
        let indices = match paint {
            Some(paint) => keep_colors(mesh, indices, paint),
            None => indices,
        };
        (!indices.is_empty() && indices.len() * 2 < most).then_some(indices)
    };
    let Some(coarse) = reduce(COARSE_SHARE, mesh.indices.len()) else {
        return;
    };
    append(mesh, &coarse, &positions, clusters);
    clusters.far = clusters.clusters.len();
    if let Some(far) = reduce(FAR_SHARE, coarse.len()) {
        append(mesh, &far, &positions, clusters);
    }
}

fn append(mesh: &Mesh, indices: &[u32], positions: &meshopt::VertexDataAdapter<'_>, result: &mut Clusters) {
    let built = meshopt::build_meshlets(indices, positions, MOST_VERTICES, MOST_TRIANGLES, 0.0);
    for meshlet in built.iter() {
        let first = result.indices.len();
        let mut corners = [0u16; MOST_VERTICES];
        for (corner, local) in meshlet.triangles.iter().enumerate().rev() {
            corners[*local as usize] = corner as u16;
        }
        let global = |local: &u8| meshlet.vertices[*local as usize];
        result.indices.extend(meshlet.triangles.iter().map(global));
        let points = meshlet
            .vertices
            .iter()
            .map(|vertex| &mesh.vertices[*vertex as usize]);
        let (center, radius) = bounding_sphere(points);
        result.clusters.push(Cluster {
            center,
            radius,
            first_triangle: first as u32 / 3,
            triangles: meshlet.triangles.len() as u32 / 3,
            vertices: meshlet.vertices.len() as u32,
            first_word: result.words.len() as u32,
        });
        pack_words(
            &corners[..meshlet.vertices.len()],
            meshlet.triangles,
            &mut result.words,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(side: u32) -> Mesh {
        let mut mesh = Mesh::default();
        for index in 0..(side + 1) * (side + 1) {
            let (x, z) = (index % (side + 1), index / (side + 1));
            mesh.vertices.push(Vertex {
                position: [x as f32, (x * z) as f32 * 0.01, z as f32],
                normal: 0,
                uv: [0.0; 2],
            });
        }
        for z in 0..side {
            for x in 0..side {
                let corner = z * (side + 1) + x;
                let below = corner + side + 1;
                mesh.indices
                    .extend([corner, below, corner + 1, corner + 1, below, below + 1]);
            }
        }
        mesh
    }

    fn sorted(indices: &[u32]) -> Vec<[u32; 3]> {
        let mut triangles: Vec<[u32; 3]> = indices.as_chunks::<3>().0.to_vec();
        for triangle in &mut triangles {
            let least = (0..3).min_by_key(|corner| triangle[*corner]).unwrap();
            triangle.rotate_left(least);
        }
        triangles.sort_unstable();
        triangles
    }

    #[test]
    fn clusters_keep_every_triangle_and_its_winding() {
        let mesh = grid(40);
        let built = build_clusters(&mesh).unwrap();
        assert_eq!(sorted(&built.indices), sorted(&mesh.indices));
        let mut next = 0;
        for cluster in &built.clusters {
            assert_eq!(cluster.first_triangle, next);
            next += cluster.triangles;
        }
        assert_eq!(next as usize, mesh.triangle_count());
    }

    #[test]
    fn a_coarse_shape_follows_the_whole_one() {
        let mesh = grid(40);
        let whole = build_clusters(&mesh).unwrap();
        let mut built = whole.clone();
        add_coarse(&mesh, &mut built, None);
        assert_eq!(built.coarse, whole.clusters.len());
        assert_eq!(built.indices[..whole.indices.len()], whole.indices);
        let coarse = &built.clusters[built.coarse..built.far];
        let count = |list: &[Cluster]| list.iter().map(|cluster| cluster.triangles).sum::<u32>();
        let triangles = count(coarse);
        let far = count(&built.clusters[built.far..]);
        assert!(far > 0 && far * 2 < triangles);
        assert!(
            triangles > 0 && triangles as usize <= (mesh.triangle_count() / COARSE_SHARE).max(COARSE_LEAST)
        );
        assert_eq!(coarse[0].first_triangle as usize, mesh.triangle_count());
    }

    #[test]
    fn small_meshes_stay_whole() {
        let mesh = grid(3);
        let mut built = build_clusters(&mesh).unwrap();
        add_coarse(&mesh, &mut built, None);
        assert_eq!(built.coarse, built.clusters.len());
    }

    #[test]
    fn packed_words_lead_back_to_the_same_vertices() {
        let mesh = grid(23);
        let built = build_clusters(&mesh).unwrap();
        for cluster in &built.clusters {
            let words = &built.words[cluster.first_word as usize..];
            let bytes = cluster.vertices.div_ceil(2) as usize * 4;
            for corner in 0..cluster.triangles as usize * 3 {
                let place = bytes + corner;
                let local = (words[place / 4] >> (place % 4 * 8) & 255) as usize;
                assert!(local < cluster.vertices as usize);
                let source = words[local / 2] >> (local % 2 * 16) & 0xffff;
                let first = cluster.first_triangle as usize * 3;
                assert_eq!(
                    built.indices[first + source as usize],
                    built.indices[first + corner]
                );
            }
        }
    }

    #[test]
    fn every_vertex_is_inside_the_sphere_of_its_cluster() {
        let mesh = grid(17);
        let built = build_clusters(&mesh).unwrap();
        for cluster in &built.clusters {
            let first = cluster.first_triangle as usize * 3;
            for index in &built.indices[first..first + cluster.triangles as usize * 3] {
                let point = Vec3::from(mesh.vertices[*index as usize].position);
                assert!(point.distance(cluster.center) <= cluster.radius);
            }
        }
    }
}
