use std::path::PathBuf;
use thrust_asset::Mesh;
use thrust_core::math::{Affine3A, Vec3, vec3};
use thrust_core::{Error, Pose, Result};
use thrust_scene::{
    Environment, Instance, Material, MaterialId, MeshId, Motion, SceneDesc, SceneMesh, Visibility,
};
use thrust_xr::Hand;

pub const HANDS: [usize; 2] = [1, 2];

fn block(size: Vec3) -> Mesh {
    let mut mesh = Mesh::default();
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        for side in [-0.5, 0.5] {
            let normal = axis * side;
            let first = vec3(axis.y, axis.z, axis.x) * 0.5;
            let second = (normal * 2.0).cross(first);
            let corner = |u: f32, v: f32| ((normal + first * u + second * v) * size).to_array();
            mesh.quad(
                [
                    corner(-1.0, -1.0),
                    corner(1.0, -1.0),
                    corner(1.0, 1.0),
                    corner(-1.0, 1.0),
                ],
                [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                (normal * 2.0).to_array(),
            );
        }
    }
    mesh
}

pub fn scene() -> SceneDesc {
    let material = |color, roughness| Material {
        color,
        roughness,
        ..Material::default()
    };
    let mesh = |material, size| SceneMesh {
        parts: vec![(material, block(size))],
        flexible: false,
    };
    let place = |mesh, position, motion| Instance {
        mesh,
        transform: Affine3A::from_translation(position),
        visibility: Visibility::Solid,
        motion,
    };
    let mut instances = vec![place(MeshId(0), vec3(0.0, -0.05, 0.0), Motion::Still)];
    instances.extend(HANDS.map(|_| place(MeshId(1), Vec3::ZERO, Motion::Guided)));
    for index in 0..24 {
        let angle = index as f32 / 24.0 * std::f32::consts::TAU;
        let position = vec3(angle.sin() * 4.0, 1.0, -angle.cos() * 4.0);
        instances.push(place(MeshId(2 + index % 2), position, Motion::Still));
    }
    SceneDesc {
        materials: vec![
            material([0.35, 0.36, 0.38], 0.8),
            material([0.1, 0.5, 0.9], 0.4),
            material([0.8, 0.35, 0.15], 0.5),
            material([0.85, 0.8, 0.7], 0.15),
        ],
        meshes: vec![
            mesh(MaterialId(0), vec3(60.0, 0.1, 60.0)),
            mesh(MaterialId(1), vec3(0.05, 0.05, 0.16)),
            mesh(MaterialId(2), vec3(0.4, 2.0, 0.4)),
            mesh(MaterialId(3), vec3(0.6, 2.0, 0.6)),
        ],
        instances,
        ..SceneDesc::default()
    }
}

pub fn placed(pose: Pose) -> Affine3A {
    Affine3A::from_rotation_translation(pose.rotation, pose.position)
}

pub fn folder() -> Result<PathBuf> {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.cache/headset");
    std::fs::create_dir_all(&folder).map_err(Error::wrap("example.cache", folder.display()))?;
    Ok(folder)
}

pub fn option(name: &str) -> Option<f32> {
    let mut words = std::env::args();
    words.find(|word| word == name)?;
    words.next()?.parse().ok()
}

pub fn leaving(hands: &[Hand; 2]) -> bool {
    hands.iter().all(|hand| hand.menu) || hands.iter().all(|hand| hand.stick_pressed)
}

pub fn morning() -> Environment {
    Environment {
        hour: 10.0,
        cloud_cover: 0.2,
        rain: 0.0,
        wetness: 0.0,
        ..Environment::default()
    }
}

pub fn side_by_side([left, right]: [&[u8]; 2], width: u32) -> Vec<u8> {
    let row = width as usize * 4;
    let mut wide = Vec::with_capacity(left.len() * 2);
    for (left, right) in left.chunks(row).zip(right.chunks(row)) {
        wide.extend_from_slice(left);
        wide.extend_from_slice(right);
    }
    wide
}
