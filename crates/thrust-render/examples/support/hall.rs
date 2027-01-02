use super::{ball, colored, single};
use thrust_asset::Mesh;
use thrust_core::math::{Affine3A, Vec3, vec3};
use thrust_render::{Instance, Material, MaterialId, MeshId, SceneDesc, SceneMesh};

pub const RED: Vec3 = vec3(3.4, 1.7, 3.3);
const TILE: f32 = 1.0;

fn block(low: Vec3, high: Vec3, mesh: &mut Mesh) {
    let (middle, half) = ((low + high) * 0.5, (high - low) * 0.5);
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        for normal in [axis, -axis] {
            let up = if axis == Vec3::Y { Vec3::NEG_Z } else { Vec3::Y };
            let right = up.cross(normal);
            let corner = |u: f32, v: f32| (middle + (normal + right * u + up * v) * half).to_array();
            let corners = [
                corner(-1.0, -1.0),
                corner(1.0, -1.0),
                corner(1.0, 1.0),
                corner(-1.0, 1.0),
            ];
            let uvs = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
            mesh.quad(corners, uvs, normal.to_array());
        }
    }
}

fn tiles(odd: i32) -> Mesh {
    let mut mesh = Mesh::default();
    for (x, z) in (-12..12).flat_map(|x| (-30..12).map(move |z| (x, z))) {
        if (x + z) & 1 == odd {
            let low = vec3(x as f32, -0.2, z as f32) * vec3(TILE, 1.0, TILE);
            block(low, low + vec3(TILE, 0.2, TILE), &mut mesh);
        }
    }
    mesh
}

fn hall() -> Mesh {
    let mut mesh = Mesh::default();
    for side in [-1.0, 1.0] {
        for step in 0..11 {
            let foot = vec3(side * 4.6, 0.0, 6.0 - step as f32 * 3.0);
            block(
                foot - vec3(0.45, 0.0, 0.45),
                foot + vec3(0.45, 0.25, 0.45),
                &mut mesh,
            );
            block(foot - vec3(0.3, 0.0, 0.3), foot + vec3(0.3, 4.4, 0.3), &mut mesh);
        }
        let beam = vec3(side * 4.6, 4.4, -12.0);
        block(
            beam - vec3(0.45, 0.0, 19.0),
            beam + vec3(0.45, 0.6, 19.0),
            &mut mesh,
        );
    }
    for step in 0..11 {
        let beam = vec3(0.0, 5.0, 6.0 - step as f32 * 3.0);
        block(
            beam - vec3(5.0, 0.0, 0.15),
            beam + vec3(5.0, 0.3, 0.15),
            &mut mesh,
        );
    }
    mesh
}

fn stands() -> Mesh {
    let mut mesh = Mesh::default();
    for spot in balls() {
        let foot = vec3(spot.x, 0.0, spot.z);
        block(
            foot - vec3(0.25, 0.0, 0.25),
            foot + vec3(0.25, spot.y - 0.5, 0.25),
            &mut mesh,
        );
    }
    mesh
}

fn balls() -> Vec<Vec3> {
    let mirrored = |step: i32| {
        let z = RED.z - step as f32 * 3.0;
        [vec3(RED.x, RED.y, z), vec3(-RED.x, RED.y, z)]
    };
    (0..6).flat_map(mirrored).collect()
}

pub fn scene() -> SceneDesc {
    let materials = vec![
        colored([0.62, 0.6, 0.55], 0.8),
        colored([0.12, 0.13, 0.15], 0.6),
        colored([0.7, 0.66, 0.58], 0.9),
        colored([0.1, 0.25, 0.55], 0.5),
        Material {
            emissive: 1.5,
            ..colored([0.8, 0.02, 0.02], 0.9)
        },
    ];
    let mut round = ball(48, 0.0);
    for vertex in &mut round.vertices {
        vertex.position = (Vec3::from_array(vertex.position) * 0.5).to_array();
    }
    let meshes = vec![
        single(0, tiles(0)),
        single(1, tiles(1)),
        single(2, hall()),
        single(2, stands()),
        SceneMesh::new(MaterialId(3), round.clone()),
        SceneMesh::new(MaterialId(4), round),
    ];
    let still = (0..4).map(|mesh| Instance::new(MeshId(mesh), Affine3A::IDENTITY));
    let round = balls().into_iter().map(|spot| {
        Instance::new(
            MeshId(4 + usize::from(spot == RED)),
            Affine3A::from_translation(spot),
        )
    });
    SceneDesc {
        instances: still.chain(round).collect(),
        materials,
        meshes,
        ..SceneDesc::default()
    }
}
