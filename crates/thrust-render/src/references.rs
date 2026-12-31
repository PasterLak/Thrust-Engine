use thrust_core::{Error, Result};
use thrust_scene::{MaterialId, MeshId, SceneDesc};

pub(crate) fn check_references(desc: &SceneDesc) -> Result<()> {
    let bad = |text: String| Err(Error::new("render.scene", text));
    let (meshes, materials) = (desc.meshes.len(), desc.materials.len());
    for (index, mesh) in desc.meshes.iter().enumerate() {
        for (material, part) in &mesh.parts {
            if *material >= MaterialId(materials) {
                return bad(format!("mesh {index} uses material {material} of {materials}"));
            }
            let highest = part.indices.iter().max().map_or(0, |highest| *highest as usize);
            if !part.indices.is_empty() && highest >= part.vertices.len() {
                return bad(format!(
                    "mesh {index} uses vertex {highest} of {}",
                    part.vertices.len()
                ));
            }
        }
    }
    for (index, instance) in desc.instances.iter().enumerate() {
        if instance.mesh >= MeshId(meshes) {
            return bad(format!(
                "instance {index} uses mesh {} of {meshes}",
                instance.mesh
            ));
        }
        if !instance.transform.is_finite() {
            return bad(format!("the place of instance {index} is not finite"));
        }
    }
    match desc
        .decals
        .iter()
        .find(|decal| decal.material >= MaterialId(materials))
    {
        Some(decal) => bad(format!("a decal uses material {} of {materials}", decal.material)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_asset::Mesh;
    use thrust_core::math::{Affine3A, Vec3};
    use thrust_scene::{Instance, Material, Motion, SceneMesh, Visibility};

    fn scene() -> SceneDesc {
        let part = Mesh {
            vertices: vec![Default::default(); 3],
            indices: vec![0, 1, 2],
        };
        SceneDesc {
            materials: vec![Material::default()],
            meshes: vec![SceneMesh {
                parts: vec![(MaterialId(0), part)],
                flexible: false,
            }],
            instances: vec![Instance {
                mesh: MeshId(0),
                transform: Affine3A::IDENTITY,
                visibility: Visibility::Solid,
                motion: Motion::Still,
            }],
            ..SceneDesc::default()
        }
    }

    #[test]
    fn wrong_numbers_are_refused_before_the_card_sees_them() {
        assert!(check_references(&scene()).is_ok());
        let spoils: [fn(&mut SceneDesc); 5] = [
            |desc| desc.meshes[0].parts[0].0 = MaterialId(1),
            |desc| desc.meshes[0].parts[0].1.indices[1] = 3,
            |desc| desc.instances[0].mesh = MeshId(1),
            |desc| desc.instances[0].transform.translation = Vec3::NAN.into(),
            |desc| desc.materials.clear(),
        ];
        for spoil in spoils {
            let mut desc = scene();
            spoil(&mut desc);
            assert!(check_references(&desc).is_err());
        }
    }
}
