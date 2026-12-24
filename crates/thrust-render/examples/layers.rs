mod support;

use std::f32::consts::{PI, TAU};
use support::{FIELD, SIZE, Stage, Timing, colored, difference, floor};
use thrust_asset::{Mesh, Vertex, encode_normal};
use thrust_core::math::{Affine3A, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_render::{Instance, Material, Motion, SceneDesc, SceneMesh, Visibility};

const SAMPLES: u32 = 300;
const LIMIT: f32 = 1.0;
const METAL: usize = 2;
const METAL_LIMIT: f32 = 16.0;

fn ball(rings: u32, bumps: f32) -> Mesh {
    let mut mesh = Mesh::default();
    let columns = rings * 2;
    for ring in 0..=rings {
        for column in 0..=columns {
            let (v, u) = (ring as f32 / rings as f32, column as f32 / columns as f32);
            let (up, around) = (v * PI, u * TAU);
            let normal = vec3(up.sin() * around.cos(), up.cos(), up.sin() * around.sin());
            let reach = 1.0 + 0.2 * (around * bumps).sin() * up.sin();
            mesh.vertices.push(Vertex {
                position: (normal * reach).to_array(),
                normal: encode_normal(normal.to_array()),
                uv: [u, v],
            });
        }
    }
    for corner in (0..rings).flat_map(|ring| (0..columns).map(move |column| ring * (columns + 1) + column)) {
        let below = corner + columns + 1;
        mesh.indices
            .extend([corner, corner + 1, below, corner + 1, below + 1, below]);
    }
    mesh
}

fn spot(material: usize) -> Vec3 {
    vec3(material as f32 * 2.2 - 8.8, 1.0, 0.0)
}

fn underside(stage: &Stage, center: Vec3) -> Vec<bool> {
    let forward = (stage.target - stage.eye).normalize();
    let right = forward.cross(Vec3::Y).normalize();
    let up = right.cross(forward);
    let [width, height] = SIZE.map(|size| size as f32);
    let slope = (0.5 * FIELD).tan();
    let away = center - stage.eye;
    let inside = |pixel: u32| {
        let x = ((pixel % SIZE[0]) as f32 + 0.5) / width * 2.0 - 1.0;
        let y = 1.0 - ((pixel / SIZE[0]) as f32 + 0.5) / height * 2.0;
        let ray = (forward + right * (x * slope * width / height) + up * (y * slope)).normalize();
        let along = ray.dot(away);
        let depth = along * along - away.length_squared() + 0.94;
        depth > 0.0 && (ray * (along - depth.sqrt()) - away).y < 0.0
    };
    (0..SIZE[0] * SIZE[1]).map(inside).collect()
}

fn single(material: usize, mesh: Mesh) -> SceneMesh {
    SceneMesh {
        parts: vec![(material, mesh)],
        flexible: false,
    }
}

fn place(mesh: usize, position: Vec3) -> Instance {
    Instance {
        mesh,
        transform: Affine3A::from_translation(position),
        visibility: Visibility::Solid,
        motion: Motion::Still,
    }
}

fn scene(layered: bool) -> SceneDesc {
    let amount = if layered { 1.0 } else { 0.0 };
    let coat = |color, roughness, metal| Material {
        metal,
        coat: amount,
        ..colored(color, roughness)
    };
    let sheen = |color| Material {
        sheen: amount,
        ..colored(color, 1.0)
    };
    let brushed = |color, roughness, along| Material {
        metal: 1.0,
        brushed: along * amount,
        ..colored(color, roughness)
    };
    let materials = vec![
        colored([0.45; 3], 0.9),
        coat([0.6, 0.03, 0.02], 0.6, 0.0),
        coat([0.1, 0.25, 0.6], 0.45, 1.0),
        coat([0.3, 0.14, 0.05], 0.7, 0.0),
        sheen([0.25, 0.01, 0.04]),
        sheen([0.03, 0.05, 0.2]),
        brushed([0.75, 0.75, 0.78], 0.45, 0.85),
        brushed([0.8, 0.5, 0.25], 0.4, -0.85),
    ];
    let mut meshes = vec![floor(0, 60.0)];
    let mut instances = vec![place(0, Vec3::ZERO)];
    for material in 1..materials.len() {
        meshes.push(single(material, ball(64, 0.0)));
        instances.push(place(material, spot(material)));
    }
    SceneDesc {
        materials,
        meshes,
        instances,
        ..SceneDesc::default()
    }
}

fn main() -> Result<()> {
    let mut stage = Stage::new("layers")?;
    stage.eye = vec3(0.0, 2.4, 10.5);
    let mut apart = [0.0; 2];
    let mut pictures = Vec::new();
    for (index, name) in ["plain", "layered"].into_iter().enumerate() {
        stage.load(&scene(index == 1))?;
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
        apart[index] = difference(&quick, &exact, &everywhere);
        println!("{name}: mean difference to the path tracer {:.2}", apart[index]);
        let metal = difference(&quick, &exact, &underside(&stage, spot(METAL)));
        println!("  metal above the ground: {metal:.2}");
        if metal > METAL_LIMIT {
            return Err(Error::new(
                "layers.metal",
                "rough metal misses the ground below it",
            ));
        }
        timing.report(&["gbuffer", "compose"]);
        pictures.push(quick);
    }
    let everywhere = vec![true; pictures[0].len() / 4];
    let shown = difference(&pictures[0], &pictures[1], &everywhere);
    println!("layers change the picture by {shown:.2}");
    if apart[1] - apart[0] > LIMIT || shown < 0.5 {
        return Err(Error::new(
            "layers.picture",
            "coat, sheen or grooves differ from the path tracer",
        ));
    }
    stage.finish()
}
