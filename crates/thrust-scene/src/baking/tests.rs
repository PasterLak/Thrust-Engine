use super::*;
use crate::baked::BakedMood;
use crate::{Instance, MaterialId, MeshId, SceneMesh};
use thrust_asset::Mesh;
use thrust_core::math::{Affine3A, vec3};

fn slab(mesh: &mut Mesh, low: Vec3, high: Vec3) {
    for axis in 0..3 {
        for side in [0.0, 1.0] {
            let mut normal = Vec3::ZERO;
            normal[axis] = side * 2.0 - 1.0;
            let along = normal.cross(if axis == 1 { Vec3::X } else { Vec3::Y }).abs();
            let up = normal.cross(along);
            let middle = (low + high) * 0.5 + normal * (high - low) * 0.5;
            let half = (high - low) * 0.5;
            let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
            mesh.quad(
                corners.map(|(x, y)| (middle + (along * x + up * y) * half).to_array()),
                [[0.0; 2]; 4],
                normal.to_array(),
            );
        }
    }
}

fn rooms(color: f32, lamps: Vec<Lamp>) -> SceneDesc {
    let mut mesh = Mesh::default();
    let thin = 0.1;
    slab(&mut mesh, vec3(-4.0, -thin, -2.0), vec3(4.0, 0.0, 2.0));
    slab(&mut mesh, vec3(-4.0, 3.0, -2.0), vec3(4.0, 3.0 + thin, 2.0));
    slab(&mut mesh, vec3(-4.0, 0.0, -2.0 - thin), vec3(4.0, 3.0, -2.0));
    slab(&mut mesh, vec3(-4.0, 0.0, 2.0), vec3(4.0, 3.0, 2.0 + thin));
    for x in [-4.0 - thin, -0.05, 4.0] {
        slab(&mut mesh, vec3(x, 0.0, -2.0), vec3(x + thin, 3.0, 2.0));
    }
    SceneDesc {
        materials: vec![Material {
            color: [color; 3],
            ..Material::default()
        }],
        meshes: vec![SceneMesh {
            parts: vec![(MaterialId(0), mesh)],
            ..SceneMesh::default()
        }],
        instances: vec![Instance {
            mesh: MeshId(0),
            transform: Affine3A::IDENTITY,
            motion: Motion::Still,
            visibility: Visibility::Solid,
        }],
        lamps,
        ..SceneDesc::default()
    }
}

fn options() -> BakeDesc {
    BakeDesc {
        low: vec3(-4.4, -0.4, -2.4),
        high: vec3(4.4, 3.4, 2.4),
        cell: 0.4,
        rays: 256,
        bounces: 12,
        suns: vec![vec3(0.3, 0.8, 0.2)],
        threads: 0,
    }
}

const NOON: BakedMood = BakedMood {
    sky: [
        Vec3::splat(0.64),
        Vec3::ZERO,
        Vec3::new(0.36, 0.36, 0.36),
        Vec3::ZERO,
    ],
    sun: Vec3::new(0.3, 0.8, 0.2),
    sun_color: Vec3::ONE,
    night: 1.0,
};

fn baked(scene: &SceneDesc) -> BakedLight {
    let folder = std::env::temp_dir();
    let store = AssetStore::folder(&folder, &folder);
    match bake(scene, &store, &options()) {
        Ok(light) => light,
        Err(error) => panic!("{error}"),
    }
}

fn lamp() -> Lamp {
    Lamp {
        position: vec3(-2.0, 1.5, 0.0),
        color: Vec3::ONE,
        radius: 50.0,
        ..Lamp::default()
    }
}

#[test]
fn light_stays_in_its_room_and_closed_rooms_are_dark_by_day() {
    let light = baked(&rooms(0.5, vec![lamp()]));
    let level = |place: Vec3, normal: Vec3| {
        let mut sum = 0.0;
        for (probe, share) in light.corners(place, normal).probes {
            let glow = light.layers[LAMPS][probe];
            sum += Glow::unpack(glow).facing(normal).x * share;
        }
        sum
    };
    for (y, z) in [(0.1, 0.0), (1.5, -1.9), (2.9, 1.9), (1.0, 0.7)] {
        let lit = level(vec3(-0.05, y, z), Vec3::NEG_X);
        let dark = level(vec3(0.05, y, z), Vec3::X);
        assert!(
            lit > 0.02 && dark < lit * 0.02,
            "{y} {z}: {lit} behind the wall {dark}"
        );
    }
    let (open, inside) = light.openness(vec3(2.0, 1.5, 0.0));
    assert!(open < 0.01 && inside == 1.0, "{open} {inside}");
}

#[test]
fn a_closed_room_keeps_the_energy_of_its_lamp() {
    let mean = |color: f32| {
        let light = baked(&rooms(color, vec![lamp()]));
        light.light(vec3(-2.0, 1.5, 0.8), &NOON).color.x
    };
    let (dim, bright) = (mean(0.2), mean(0.6));
    let expected = (0.6 / 0.4) / (0.2 / 0.8);
    let found = bright / dim;
    assert!(
        (found / expected - 1.0).abs() < 0.25,
        "{found} instead of {expected}"
    );
}

#[test]
fn open_ground_sees_the_whole_sky() {
    let mut mesh = Mesh::default();
    slab(&mut mesh, vec3(-50.0, -1.0, -50.0), vec3(50.0, 0.0, 50.0));
    let mut scene = rooms(0.0, Vec::new());
    scene.meshes[0].parts = vec![(MaterialId(0), mesh)];
    let light = baked(&scene);
    let up = light.light(vec3(0.0, 1.5, 0.0), &NOON).facing(Vec3::Y).x;
    assert!((up - 1.0).abs() < 0.25, "{up}");
    let (open, _) = light.openness(vec3(0.0, 1.5, 0.0));
    assert!(open > 0.95, "{open}");
}

#[test]
fn baked_light_survives_its_file() {
    let light = baked(&rooms(0.5, vec![lamp()]));
    let bytes = light.to_bytes();
    assert_eq!(BakedLight::from_bytes(&bytes).ok(), Some(light.clone()));
    assert!(BakedLight::from_bytes(&bytes[..bytes.len() - 1]).is_err());
    assert!(BakedLight::from_bytes(&[0; 64]).is_err());
    thrust_counting::harm(&bytes, 2000, 1 << 26, |bytes| {
        let _ = BakedLight::from_bytes(bytes);
    });
    let mut whole = vec![[0; 4]; (light.atlas()[0] * light.atlas()[1]) as usize];
    let mut parts = whole.clone();
    light.compose(&NOON, 0..light.atlas()[1], &mut whole);
    let width = light.atlas()[0] as usize;
    for row in 0..light.atlas()[1] {
        light.compose(&NOON, row..row + 1, &mut parts[row as usize * width..][..width]);
    }
    assert_eq!(whole, parts);
}
