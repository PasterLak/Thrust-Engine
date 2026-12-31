use crate::clusters::MeshClusters;
use crate::scene::{Material, MaterialFlags, SceneDesc, SceneMesh};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use thrust_asset::Mesh;

fn vertices(part: &Mesh) -> &[u8] {
    bytemuck::cast_slice(&part.vertices)
}

fn kind(material: &Material) -> [bool; 3] {
    [
        material.opaque(),
        material.cutout,
        material.flags.contains(MaterialFlags::PAINTED),
    ]
}

fn key(mesh: &SceneMesh, materials: &[Material]) -> u64 {
    let mut hasher = DefaultHasher::new();
    for (material, part) in &mesh.parts {
        kind(&materials[material.0]).hash(&mut hasher);
        vertices(part).hash(&mut hasher);
        part.indices.hash(&mut hasher);
    }
    hasher.finish()
}

fn same(a: &SceneMesh, b: &SceneMesh, materials: &[Material]) -> bool {
    let parts = a.parts.iter().zip(&b.parts);
    a.parts.len() == b.parts.len()
        && parts.into_iter().all(|((left, first), (right, second))| {
            kind(&materials[left.0]) == kind(&materials[right.0])
                && first.indices == second.indices
                && vertices(first) == vertices(second)
        })
}

pub(crate) fn shared(
    desc: &SceneDesc,
    clusters: &[MeshClusters],
    skinned: impl Fn(usize) -> bool,
) -> Vec<Option<usize>> {
    let split = |mesh: usize| !clusters[mesh].is_empty();
    twins(&desc.meshes, &desc.materials, skinned, split)
}

fn twins(
    meshes: &[SceneMesh],
    materials: &[Material],
    alone: impl Fn(usize) -> bool,
    split: impl Fn(usize) -> bool,
) -> Vec<Option<usize>> {
    let mut known: HashMap<(u64, bool), Vec<usize>> = HashMap::new();
    let find = |(index, mesh): (usize, &SceneMesh)| {
        if mesh.flexible || mesh.parts.is_empty() || alone(index) {
            return None;
        }
        let owners = known.entry((key(mesh, materials), split(index))).or_default();
        let twin = owners
            .iter()
            .copied()
            .find(|owner| same(&meshes[*owner], mesh, materials));
        if twin.is_none() {
            owners.push(index);
        }
        twin
    };
    meshes.iter().enumerate().map(find).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_asset::Vertex;
    use thrust_scene::MaterialId;

    fn mesh(material: usize, x: f32, flexible: bool) -> SceneMesh {
        let corner = |y: f32| Vertex {
            position: [x, y, 0.0],
            normal: 0,
            uv: [0.0; 2],
        };
        let part = Mesh {
            vertices: vec![corner(0.0), corner(1.0), corner(2.0)],
            indices: vec![0, 1, 2],
        };
        SceneMesh {
            parts: vec![(MaterialId(material), part)],
            flexible,
        }
    }

    #[test]
    fn only_equal_rigid_meshes_share_their_geometry() {
        let cutout = Material {
            cutout: true,
            ..Material::default()
        };
        let materials = [Material::default(), Material::default(), cutout];
        let meshes = [
            mesh(0, 1.0, false),
            mesh(1, 1.0, false),
            mesh(1, 2.0, false),
            mesh(2, 1.0, false),
            mesh(0, 1.0, true),
            mesh(0, 1.0, false),
            mesh(1, 1.0, false),
            mesh(1, 1.0, false),
        ];
        let found = twins(&meshes, &materials, |index| index == 5, |index| index == 7);
        assert_eq!(found, [None, Some(0), None, None, None, None, Some(0), None]);
    }
}
