#[cfg(target_family = "wasm")]
use crate::without_meshopt as meshopt;
use crate::{Mesh, decode_normal};
use std::collections::HashMap;
use thrust_core::Random;

const NORMAL_WEIGHT: f32 = 0.5;
const LEAST: usize = 32;

pub(crate) fn compact(mesh: &Mesh, indices: &[u32]) -> Mesh {
    compact_from(mesh, indices).0
}

pub(crate) fn compact_from(mesh: &Mesh, indices: &[u32]) -> (Mesh, Vec<u32>) {
    let mut sources = Vec::new();
    let mut remap = vec![u32::MAX; mesh.vertices.len()];
    let mut result = Mesh {
        vertices: Vec::new(),
        indices: Vec::with_capacity(indices.len()),
    };
    for index in indices {
        let slot = &mut remap[*index as usize];
        if *slot == u32::MAX {
            *slot = result.vertices.len() as u32;
            result.vertices.push(mesh.vertices[*index as usize]);
            sources.push(*index);
        }
        result.indices.push(*slot);
    }
    (result, sources)
}

pub fn simplify_surface(mesh: &Mesh, error: f32) -> Mesh {
    if mesh.check().is_err() {
        return mesh.clone();
    }
    reduce(mesh, 0, error, meshopt::SimplifyOptions::LockBorder)
}

pub(crate) fn simplify(mesh: &Mesh, ratio: f32) -> Mesh {
    let target = (mesh.triangle_count() as f32 * ratio) as usize * 3;
    reduce(mesh, target, 0.05, meshopt::SimplifyOptions::Prune)
}

fn welded(mesh: &Mesh) -> Mesh {
    let mut slots = HashMap::with_capacity(mesh.vertices.len());
    let mut remap = Vec::with_capacity(mesh.vertices.len());
    let mut vertices = Vec::new();
    for vertex in &mesh.vertices {
        let round = |value: f32, scale: f32| (value * scale).round() as i32;
        let normal = decode_normal(vertex.normal).map(|value| round(value, 200.0));
        let place = vertex.position.map(|value| round(value, 1e5));
        let uv = vertex.uv.map(|value| round(value, 1e4));
        remap.push(*slots.entry((place, normal, uv)).or_insert_with(|| {
            vertices.push(*vertex);
            vertices.len() as u32 - 1
        }));
    }
    let mut indices = Vec::with_capacity(mesh.indices.len());
    for corners in mesh.indices.as_chunks::<3>().0 {
        let [a, b, c] = corners.map(|corner| remap[corner as usize]);
        if a != b && b != c && c != a {
            indices.extend([a, b, c]);
        }
    }
    Mesh { vertices, indices }
}

pub(crate) fn simplify_smooth(mesh: &Mesh, ratio: f32) -> Mesh {
    if mesh.triangle_count() < LEAST {
        return mesh.clone();
    }
    let target = (mesh.triangle_count() as f32 * ratio) as usize * 3;
    let mesh = welded(mesh);
    let Ok(positions) = meshopt::VertexDataAdapter::new(
        bytemuck::cast_slice(&mesh.vertices),
        size_of::<crate::Vertex>(),
        0,
    ) else {
        return mesh;
    };
    let normals: Vec<f32> = mesh
        .vertices
        .iter()
        .flat_map(|vertex| decode_normal(vertex.normal))
        .collect();
    let indices = meshopt::simplify_with_attributes_and_locks(
        &mesh.indices,
        &positions,
        &normals,
        &[NORMAL_WEIGHT; 3],
        size_of::<[f32; 3]>(),
        &vec![false; mesh.vertices.len()],
        target,
        0.03,
        meshopt::SimplifyOptions::Prune,
        None,
    );
    compact(&mesh, &indices)
}

fn reduce(mesh: &Mesh, target: usize, error: f32, options: meshopt::SimplifyOptions) -> Mesh {
    let Ok(positions) = meshopt::VertexDataAdapter::new(
        bytemuck::cast_slice(&mesh.vertices),
        size_of::<crate::Vertex>(),
        0,
    ) else {
        return mesh.clone();
    };
    let indices = meshopt::simplify(&mesh.indices, &positions, target, error, options, None);
    compact(mesh, &indices)
}

pub(crate) fn thin_foliage(mesh: &Mesh, ratio: f32, growth: f32) -> Mesh {
    let mut parents = joined(mesh);
    let count = mesh.vertices.len();
    let mut keep = vec![None; count];
    let mut centers = vec![([0f32; 3], 0f32); count];
    let mut random = Random::new(11);
    for (index, vertex) in mesh.vertices.iter().enumerate() {
        let root = find(&mut parents, index as u32) as usize;
        keep[root].get_or_insert_with(|| random.unit() < ratio);
        let (sum, weight) = &mut centers[root];
        for (total, value) in sum.iter_mut().zip(vertex.position) {
            *total += value;
        }
        *weight += 1.0;
    }
    let indices: Vec<u32> = mesh
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|triangle| keep[find(&mut parents, triangle[0]) as usize] == Some(true))
        .flatten()
        .copied()
        .collect();
    let mut grown = mesh.clone();
    for (index, vertex) in grown.vertices.iter_mut().enumerate() {
        let (sum, weight) = centers[find(&mut parents, index as u32) as usize];
        for (value, total) in vertex.position.iter_mut().zip(sum) {
            let center = total / weight;
            *value = center + (*value - center) * growth;
        }
    }
    compact(&grown, &indices)
}

fn joined(mesh: &Mesh) -> Vec<u32> {
    let mut parents: Vec<u32> = (0..mesh.vertices.len() as u32).collect();
    weld_duplicates(mesh, &mut parents);
    for triangle in mesh.indices.as_chunks::<3>().0 {
        let root = find(&mut parents, triangle[0]);
        for corner in &triangle[1..] {
            let other = find(&mut parents, *corner);
            parents[other as usize] = root;
        }
    }
    parents
}

pub(crate) fn clusters(mesh: &Mesh) -> Vec<u32> {
    let mut parents = joined(mesh);
    (0..parents.len() as u32)
        .map(|index| find(&mut parents, index))
        .collect()
}

pub(crate) fn simplify_thin(mesh: &Mesh, indices: &[u32], ratio: f32) -> Mesh {
    let part = compact(mesh, indices);
    if part.indices.is_empty() {
        return part;
    }
    let target = (part.triangle_count() as f32 * ratio) as usize * 3;
    reduce(&part, target, 0.05, meshopt::SimplifyOptions::None)
}

fn weld_duplicates(mesh: &Mesh, parents: &mut [u32]) {
    let mut order: Vec<u32> = (0..mesh.vertices.len() as u32).collect();
    let key = |index: &u32| mesh.vertices[*index as usize].position.map(f32::to_bits);
    order.sort_unstable_by_key(key);
    for pair in order.windows(2) {
        if key(&pair[0]) == key(&pair[1]) {
            let (a, b) = (find(parents, pair[0]), find(parents, pair[1]));
            parents[b as usize] = a;
        }
    }
}

fn find(parents: &mut [u32], mut node: u32) -> u32 {
    while parents[node as usize] != node {
        parents[node as usize] = parents[parents[node as usize] as usize];
        node = parents[node as usize];
    }
    node
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaves(count: usize) -> Mesh {
        let mut mesh = Mesh::default();
        for leaf in 0..count {
            let x = leaf as f32 * 10.0;
            let corners = [
                [x, 0.0, 0.0],
                [x + 1.0, 0.0, 0.0],
                [x + 1.0, 1.0, 0.0],
                [x, 1.0, 0.0],
            ];
            mesh.quad(corners, [[0.0; 2]; 4], [0.0, 0.0, 1.0]);
        }
        mesh
    }

    #[test]
    fn smooth_reduction_keeps_the_shading_of_a_crease() {
        let mut mesh = Mesh::default();
        for row in 0..64 {
            for column in 0..64 {
                let [x, z] = [column, row].map(|value| value as f32 / 64.0);
                let step = 1.0 / 64.0;
                let normal = if column < 32 {
                    [0.0, 1.0, 0.0]
                } else {
                    [0.6, 0.8, 0.0]
                };
                let corners = [
                    [x, 0.0, z],
                    [x, 0.0, z + step],
                    [x + step, 0.0, z + step],
                    [x + step, 0.0, z],
                ];
                mesh.quad(corners, [[0.0; 2]; 4], normal);
            }
        }
        let reduced = simplify_smooth(&mesh, 0.02);
        assert!(reduced.triangle_count() < mesh.triangle_count() / 20);
        for corners in reduced.indices.as_chunks::<3>().0 {
            let normals = corners.map(|corner| decode_normal(reduced.vertices[corner as usize].normal));
            for [x, _, _] in normals {
                assert!((x - normals[0][0]).abs() < 0.05);
            }
        }
    }

    #[test]
    fn thinning_keeps_whole_leaves_and_scales_them() {
        let thinned = thin_foliage(&leaves(1000), 0.25, 2.0);
        assert_eq!(thinned.indices.len() % 6, 0);
        assert!((150..350).contains(&(thinned.triangle_count() / 2)));
        let width = thinned.vertices[1].position[0] - thinned.vertices[0].position[0];
        assert!((width - 2.0).abs() < 1e-3);
    }
}
