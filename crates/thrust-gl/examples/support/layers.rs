use super::scene::{Shot, ball, placed};
use thrust_asset::Mesh;
use thrust_core::math::{Vec3, vec3};
use thrust_raster::{Environment, Material, MaterialId, Motion, SceneDesc, SceneMesh};

fn floor() -> Mesh {
    let mut mesh = Mesh::default();
    let corners = [[-60.0, 60.0], [60.0, 60.0], [60.0, -60.0], [-60.0, -60.0]];
    mesh.quad(
        corners.map(|[x, z]| [x, 0.0, z]),
        [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
        [0.0, 1.0, 0.0],
    );
    mesh
}

pub fn balls(amount: f32) -> SceneDesc {
    let plain = |color, roughness| Material {
        color,
        roughness,
        ..Material::default()
    };
    let coat = |color, roughness, metal| Material {
        metal,
        coat: amount,
        ..plain(color, roughness)
    };
    let sheen = |color| Material {
        sheen: amount,
        ..plain(color, 1.0)
    };
    let brushed = |color, roughness, along: f32| Material {
        metal: 1.0,
        brushed: along * amount,
        ..plain(color, roughness)
    };
    let materials = vec![
        plain([0.45; 3], 0.9),
        coat([0.6, 0.03, 0.02], 0.6, 0.0),
        coat([0.1, 0.25, 0.6], 0.45, 1.0),
        coat([0.3, 0.14, 0.05], 0.7, 0.0),
        sheen([0.25, 0.01, 0.04]),
        sheen([0.03, 0.05, 0.2]),
        brushed([0.75, 0.75, 0.78], 0.45, 0.85),
        brushed([0.8, 0.5, 0.25], 0.4, -0.85),
    ];
    let single = |(material, mesh)| SceneMesh {
        parts: vec![(material, mesh)],
        flexible: false,
    };
    let still = |mesh, position| placed(mesh, position, 0.0, 1.0, Motion::Still);
    let shapes =
        (0..materials.len()).map(|index| (MaterialId(index), if index == 0 { floor() } else { ball(64) }));
    SceneDesc {
        meshes: shapes.map(single).collect(),
        instances: (0..materials.len())
            .map(|index| match index {
                0 => still(0, Vec3::ZERO),
                _ => still(index, vec3(index as f32 * 2.2 - 8.8, 1.0, 0.0)),
            })
            .collect(),
        materials,
        ..SceneDesc::default()
    }
}

pub fn shot(name: &'static str) -> Shot {
    Shot {
        name,
        eye: vec3(0.0, 2.4, 10.5),
        target: vec3(0.0, 1.0, 0.0),
        environment: Environment {
            hour: 10.0,
            cloud_cover: 0.1,
            ..Environment::default()
        },
    }
}
