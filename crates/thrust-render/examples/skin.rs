mod support;

use support::{Stage, Timing, colored, difference, floor};
use thrust_asset::{Mesh, Vertex, encode_normal};
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_render::{
    Instance, Lamp, Material, MaterialFlags, MaterialId, MeshId, Motion, SceneDesc, SceneMesh, SceneRoom,
    Visibility,
};

const SAMPLES: usize = 192;
const LIMIT: f32 = 1.5;

fn capsule(material: usize, radius: f32, half: f32) -> SceneMesh {
    let (rows, columns) = (48u32, 64u32);
    let mut mesh = Mesh::default();
    for row in 0..=rows {
        for column in 0..=columns {
            let down = row as f32 / rows as f32 * std::f32::consts::PI;
            let turn = column as f32 / columns as f32 * std::f32::consts::TAU;
            let normal = vec3(down.sin() * turn.cos(), down.cos(), down.sin() * turn.sin());
            let lift = if row * 2 < rows { half } else { -half };
            mesh.vertices.push(Vertex {
                position: (normal * radius + Vec3::Y * lift).to_array(),
                normal: encode_normal(normal.to_array()),
                uv: [0.0, 0.0],
            });
        }
    }
    for row in 0..rows {
        for column in 0..columns {
            let a = row * (columns + 1) + column;
            let b = a + columns + 1;
            mesh.indices.extend([a, a + 1, b, b, a + 1, b + 1]);
        }
    }
    SceneMesh {
        parts: vec![(MaterialId(material), mesh)],
        flexible: false,
    }
}

fn scene(skin: bool, lamp: bool) -> SceneDesc {
    let flesh = Material {
        flags: if skin {
            MaterialFlags::SKIN
        } else {
            MaterialFlags::NONE
        },
        ..colored([0.62, 0.4, 0.3], 0.45)
    };
    let place = |mesh: usize, position: Vec3| Instance {
        mesh: MeshId(mesh),
        transform: Affine3A::from_rotation_translation(Quat::from_rotation_z(0.12), position),
        visibility: Visibility::Solid,
        motion: Motion::Still,
    };
    let mut desc = SceneDesc {
        materials: vec![colored([0.35; 3], 0.9), flesh],
        meshes: vec![floor(0, 3.0), capsule(1, 0.05, 0.0), capsule(1, 0.0085, 0.03)],
        instances: vec![
            place(0, Vec3::ZERO),
            place(1, vec3(-0.045, 0.06, 0.0)),
            place(2, vec3(0.03, 0.06, 0.0)),
            place(2, vec3(0.055, 0.06, 0.0)),
            place(2, vec3(0.08, 0.06, 0.0)),
        ],
        ..SceneDesc::default()
    };
    desc.instances[0].transform = Affine3A::IDENTITY;
    if lamp {
        desc.lamps.push(Lamp {
            position: vec3(0.1, 0.3, -0.55),
            radius: 3.0,
            color: vec3(3.0, 2.7, 2.4),
            clearance: 0.0,
            bulb: 0.01,
            ..Lamp::default()
        });
        desc.room = SceneRoom::default();
    }
    desc
}

fn main() -> Result<()> {
    let mut stage = Stage::new("skin")?;
    stage.eye = vec3(0.02, 0.12, 0.3);
    stage.target = vec3(0.015, 0.055, 0.0);
    let mut worst = 0.0f32;
    for (name, lamp, hour) in [("sun", false, 9.0), ("lamp", true, 1.0)] {
        stage.environment.hour = hour;
        let mut plain = 0.0;
        for skin in [false, true] {
            let name = format!("{name}-{}", if skin { "skin" } else { "plain" });
            stage.load(&scene(skin, lamp))?;
            for _ in 0..90 {
                stage.draw(None)?;
            }
            let mut timing = Timing::default();
            for _ in 0..30 {
                stage.draw(Some(&mut timing))?;
            }
            let quick = stage.picture(&name)?;
            stage.renderer.trace_paths(true);
            for _ in 0..SAMPLES {
                stage.draw(None)?;
            }
            let exact = stage.picture(&format!("{name}-paths"))?;
            stage.renderer.trace_paths(false);
            let everywhere = vec![true; quick.len() / 4];
            let apart = difference(&quick, &exact, &everywhere);
            println!("{name}: mean difference {apart:.2}");
            timing.report(&["lighting", "compose", "surfaces"]);
            if skin {
                worst = worst.max(apart - plain);
            } else {
                plain = apart;
            }
        }
    }
    stage.finish()?;
    if worst > LIMIT {
        return Err(Error::new(
            "example.skin",
            format!("skin adds {worst:.2}, more than {LIMIT}"),
        ));
    }
    Ok(())
}
