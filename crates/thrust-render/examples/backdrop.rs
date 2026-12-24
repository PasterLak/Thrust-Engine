mod support;

use std::f32::consts::{PI, TAU};
use std::path::Path;
use support::{SIZE, Stage, Timing, colored, difference, floor};
use thrust_asset::{Backdrop, Mesh, Vertex, encode_normal};
use thrust_core::math::{Affine3A, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_render::{Instance, Motion, SceneDesc, SceneMesh, Visibility};

const PANORAMA: [u32; 2] = [2048, 1024];
const LIMIT: f32 = 3.0;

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

fn single(material: usize, mesh: Mesh) -> SceneMesh {
    SceneMesh {
        parts: vec![(material, mesh)],
        flexible: false,
    }
}

fn studio_sky(sun: Vec3) -> Vec<Vec3> {
    let [width, height] = PANORAMA.map(|side| side as usize);
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let turn = ((x as f32 + 0.5) / width as f32 - 0.5) * TAU;
            let rise = (0.5 - (y as f32 + 0.5) / height as f32) * PI;
            let direction = vec3(turn.sin() * rise.cos(), rise.sin(), -turn.cos() * rise.cos());
            let mut color = if direction.y > 0.0 {
                vec3(0.9, 0.45, 0.2).lerp(vec3(0.08, 0.16, 0.4), direction.y.sqrt())
            } else {
                vec3(0.06, 0.05, 0.04)
            };
            let panel = direction.dot(vec3(-0.8, 0.35, 0.3).normalize()) > 0.97;
            if panel {
                color = vec3(0.4, 1.6, 3.0);
            }
            if direction.dot(sun) > 0.9999 {
                color = vec3(1.0, 0.8, 0.55) * 9000.0;
            }
            pixels.push(color);
        }
    }
    pixels
}

fn place(mesh: usize, position: Vec3) -> Instance {
    Instance {
        mesh,
        transform: Affine3A::from_translation(position),
        visibility: Visibility::Solid,
        motion: Motion::Still,
    }
}

fn settle(stage: &mut Stage, frames: u32, name: &str) -> Result<(Vec<u8>, Timing)> {
    let mut timing = Timing::default();
    for frame in 0..frames {
        stage.draw((frame >= 10).then_some(&mut timing))?;
    }
    Ok((stage.picture(name)?, timing))
}

fn main() -> Result<()> {
    let mut stage = Stage::new("backdrop")?;
    let mut mirror = colored([0.95; 3], 0.04);
    mirror.metal = 1.0;
    stage.load(&SceneDesc {
        materials: vec![colored([0.5; 3], 0.9), mirror, colored([0.7; 3], 0.6)],
        meshes: vec![floor(0, 60.0), single(1, ball(48, 0.0)), single(2, ball(48, 0.0))],
        instances: vec![
            place(0, Vec3::ZERO),
            place(1, vec3(-1.3, 1.0, 0.0)),
            place(2, vec3(1.3, 1.0, 0.0)),
        ],
        ..SceneDesc::default()
    })?;
    let (outside, mut plain) = settle(&mut stage, 90, "sky")?;
    let file = std::env::args().skip(1).find(|name| name.ends_with(".hdr"));
    let backdrop = match file {
        Some(file) => Backdrop::load(Path::new(&file))?,
        None => Backdrop::from_panorama(PANORAMA, studio_sky(vec3(0.5, 0.5, 0.6).normalize()))?,
    };
    println!("side {}, sun {:?}", backdrop.side, backdrop.sun);
    stage.renderer.set_backdrop(&mut stage.gpu, Some(&backdrop))?;
    let reserved = stage.gpu.reserved_memory();
    let (quick, mut lit) = settle(&mut stage, 120, "backdrop")?;
    stage.renderer.turn_backdrop(1.5, 1.0);
    let (turned, _) = settle(&mut stage, 90, "turned")?;
    stage.renderer.turn_backdrop(0.0, 1.0);
    stage.renderer.trace_paths(true);
    let (exact, _) = settle(&mut stage, 400, "exact")?;
    stage.renderer.trace_paths(false);
    for _ in 0..6 {
        stage.renderer.set_backdrop(&mut stage.gpu, Some(&backdrop))?;
        for _ in 0..4 {
            stage.draw(None)?;
        }
    }
    let grown = stage.gpu.reserved_memory().saturating_sub(reserved);
    stage.renderer.set_backdrop(&mut stage.gpu, None)?;
    stage.rewind();
    let (back, _) = settle(&mut stage, 90, "sky_again")?;
    println!("without a map");
    plain.report(&["sky", "sky_mips", "lighting", "compose"]);
    println!("with a map");
    lit.report(&["sky", "sky_mips", "lighting", "compose"]);
    let everywhere = vec![true; (SIZE[0] * SIZE[1]) as usize];
    let [apart, moved, left] =
        [(&quick, &exact), (&quick, &turned), (&outside, &back)].map(|(a, b)| difference(a, b, &everywhere));
    println!(
        "path tracer {apart:.2}, turned {moved:.2}, sky again {left:.2}, grown {} KB",
        grown >> 10
    );
    if apart > LIMIT || moved < 5.0 || left > 1.0 || grown > 0 {
        return Err(Error::new("backdrop.picture", "the environment map is wrong"));
    }
    stage.finish()
}
