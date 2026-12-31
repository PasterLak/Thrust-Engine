mod support;

use std::f32::consts::{PI, TAU};
use support::{Stage, Timing, colored, difference, floor};
use thrust_asset::{Fur, Mesh, Vertex, encode_normal};
use thrust_core::math::{Affine3A, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_render::{Instance, Material, MaterialId, MeshId, Motion, SceneDesc, SceneMesh, Visibility};

const SAMPLES: usize = 192;
const LIMIT: f32 = 4.5;
const RADIUS: f32 = 0.1;

fn ball() -> Mesh {
    let (rows, columns) = (32u32, 64u32);
    let mut mesh = Mesh::default();
    for row in 0..=rows {
        for column in 0..=columns {
            let (down, turn) = (
                row as f32 / rows as f32 * PI,
                column as f32 / columns as f32 * TAU,
            );
            let normal = vec3(down.sin() * turn.cos(), down.cos(), down.sin() * turn.sin());
            mesh.vertices.push(Vertex {
                position: (normal * RADIUS).to_array(),
                normal: encode_normal(normal.to_array()),
                uv: [0.5; 2],
            });
        }
    }
    for corner in (0..rows).flat_map(|row| (0..columns).map(move |column| row * (columns + 1) + column)) {
        let below = corner + columns + 1;
        mesh.indices
            .extend([corner, corner + 1, below, below, corner + 1, below + 1]);
    }
    mesh
}

fn kinds() -> [(Fur, [f32; 3], f32); 4] {
    let long = Fur {
        density: 260_000.0,
        length: [0.09, 0.13],
        thickness: 0.0005,
        joints: 7,
        comb: [0.0, -1.1, 0.0],
        clump: 0.25,
        ..Fur::default()
    };
    [
        (
            Fur {
                density: 60_000.0,
                length: [0.02, 0.035],
                thickness: 0.002,
                joints: 7,
                curl: 0.004,
                turns: 1.8,
                clump: 0.4,
                ..Fur::default()
            },
            [0.68, 0.61, 0.5],
            0.6,
        ),
        (long, [0.42, 0.24, 0.1], 0.32),
        (long, [0.03, 0.018, 0.012], 0.28),
        (
            Fur {
                density: 400_000.0,
                length: [0.012, 0.018],
                thickness: 0.0005,
                comb: [0.5, -0.8, 0.0],
                ..Fur::default()
            },
            [0.3, 0.13, 0.05],
            0.4,
        ),
    ]
}

fn scene(grown: bool) -> SceneDesc {
    let mut desc = SceneDesc {
        materials: vec![colored([0.35; 3], 0.9)],
        meshes: vec![floor(0, 3.0)],
        ..SceneDesc::default()
    };
    let place = |mesh: usize, position: Vec3| Instance {
        mesh: MeshId(mesh),
        transform: Affine3A::from_translation(position),
        visibility: Visibility::Solid,
        motion: Motion::Still,
    };
    desc.instances.push(place(0, Vec3::ZERO));
    for (index, (fur, color, roughness)) in kinds().into_iter().enumerate() {
        let under = desc.materials.len();
        desc.materials.push(colored(color.map(|part| part * 0.5), 0.95));
        desc.materials.push(Material {
            hair: true,
            ..colored(color, roughness)
        });
        let skin = ball();
        let mut parts = vec![(MaterialId(under), skin.clone())];
        if grown {
            parts.push((
                MaterialId(under + 1),
                fur.grow(&skin, |p| (p.y / RADIUS + 1.2).clamp(0.0, 1.0)),
            ));
        }
        desc.meshes.push(SceneMesh {
            parts,
            flexible: false,
        });
        let across = (index as f32 - 1.5) * 0.3;
        desc.instances
            .push(place(index + 1, vec3(across, RADIUS + 0.03, 0.0)));
    }
    desc
}

fn main() -> Result<()> {
    let mut stage = Stage::new("fur")?;
    stage.eye = vec3(0.05, 0.32, 0.95);
    stage.target = vec3(0.0, 0.1, 0.0);
    let mut apart = [0.0; 2];
    for (grown, name) in [(false, "bare"), (true, "fur")] {
        stage.load(&scene(grown))?;
        for _ in 0..90 {
            stage.draw(None)?;
        }
        let mut timing = Timing::default();
        for _ in 0..60 {
            stage.draw(Some(&mut timing))?;
        }
        let quick = stage.picture(name)?;
        stage.renderer.trace_paths(true);
        for _ in 0..SAMPLES {
            stage.draw(None)?;
        }
        let exact = stage.picture(&format!("{name}-paths"))?;
        stage.renderer.trace_paths(false);
        let everywhere = vec![true; quick.len() / 4];
        let far = difference(&quick, &exact, &everywhere);
        println!("{name}: mean difference {far:.2}");
        timing.report(&["surfaces", "gbuffer", "lighting", "compose"]);
        apart[usize::from(grown)] = far;
    }
    stage.finish()?;
    if apart[1] - apart[0] > LIMIT {
        return Err(Error::new(
            "fur.difference",
            "hair is too far from the path tracer",
        ));
    }
    Ok(())
}
