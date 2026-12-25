mod support;

use std::collections::VecDeque;
use std::f32::consts::{PI, TAU};
use support::{Stage, Timing, changed, colored, difference, floor};
use thrust_asset::{Mesh, Vertex, encode_normal};
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::{Error, Random, Result};
use thrust_render::{Instance, Motion, SceneDesc, SceneMesh, SceneRoom, Visibility};

const PER_FRAME: usize = 1000;
const ALIVE: usize = 8000;
const FRAMES: usize = 400;
const MESH_LIFE: usize = 6;

const RELOADS: usize = 20;
const SLACK: u64 = if cfg!(target_os = "macos") { 2 } else { 0 };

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

fn place(mesh: usize, position: Vec3, size: f32, motion: Motion) -> Instance {
    Instance {
        mesh,
        transform: Affine3A::from_scale_rotation_translation(
            Vec3::splat(size),
            Quat::from_rotation_y(position.x),
            position,
        ),
        visibility: Visibility::Solid,
        motion,
    }
}

fn ground() -> SceneDesc {
    SceneDesc {
        materials: vec![colored([0.4; 3], 0.9), colored([0.2, 0.4, 0.8], 0.4)],
        meshes: vec![floor(0, 60.0), single(1, ball(8, 0.0))],
        instances: vec![place(0, Vec3::ZERO, 1.0, Motion::Still)],
        ..SceneDesc::default()
    }
}

fn settle(stage: &mut Stage, name: &str) -> Result<Vec<u8>> {
    for _ in 0..60 {
        stage.draw(None)?;
    }
    stage.picture(name)
}

fn same_picture(stage: &mut Stage) -> Result<()> {
    let red = colored([0.8, 0.2, 0.1], 0.5);
    let spots = [vec3(-1.6, 1.0, 0.0), vec3(1.6, 1.0, 0.0), vec3(0.0, 1.0, -3.0)];
    let mut fixed = ground();
    fixed.materials.push(red.clone());
    fixed.meshes.push(single(2, ball(24, 5.0)));
    fixed.instances.extend([
        place(2, spots[0], 1.0, Motion::Still),
        place(1, spots[1], 1.0, Motion::Still),
        place(2, spots[2], 1.0, Motion::Guided),
    ]);
    stage.load(&fixed)?;
    let loaded = settle(stage, "loaded")?;

    let mut desc = ground();
    desc.instances
        .push(place(1, vec3(0.0, 1.0, 2.0), 1.0, Motion::Still));
    desc.room = SceneRoom {
        instances: 4,
        meshes: 1,
        parts: 1,
        materials: 1,
        lamps: 0,
        decals: 0,
        megabytes: 4,
        upload_megabytes: 2,
    };
    stage.load(&desc)?;
    let before = settle(stage, "before")?;
    let Stage { gpu, renderer, .. } = stage;
    renderer.remove_instance(1)?;
    let material = renderer.add_material(&red)?;
    let mesh = renderer.add_mesh(gpu, &single(material, ball(24, 5.0)))?;
    renderer.add_instance(&place(mesh, spots[0], 1.0, Motion::Still))?;
    renderer.add_instance(&place(1, spots[1], 1.0, Motion::Still))?;
    let guided = renderer.add_instance(&place(mesh, Vec3::Y * -9.0, 1.0, Motion::Guided))?;
    let gone = renderer.add_instance(&place(1, vec3(0.0, 1.0, 3.0), 1.0, Motion::Still))?;
    renderer.remove_instance(gone)?;
    renderer.guide(guided, Some(place(mesh, spots[2], 1.0, Motion::Guided).transform));
    let refused = renderer.remove_instance(gone).is_err() && renderer.remove_mesh(gpu, mesh).is_err();
    let spawned = settle(stage, "spawned")?;
    let area = changed(&loaded, &before, 24);
    let (same, other) = (
        difference(&loaded, &spawned, &area),
        difference(&loaded, &before, &area),
    );
    println!("mean difference: spawned to loaded {same:.3}, before spawning {other:.3}");
    if !refused || same > 1.0 || other < 20.0 {
        return Err(Error::new(
            "spawning.picture",
            "the spawned scene differs from the loaded one",
        ));
    }
    Ok(())
}

fn churn(stage: &mut Stage) -> Result<()> {
    let mut desc = ground();
    desc.room = SceneRoom {
        instances: ALIVE + PER_FRAME,
        meshes: MESH_LIFE + 4,
        parts: MESH_LIFE + 4,
        materials: 0,
        lamps: 0,
        decals: 0,
        megabytes: 24,
        upload_megabytes: 4,
    };
    stage.load(&desc)?;
    stage.eye = vec3(0.0, 14.0, 34.0);
    let mut random = Random::new(7);
    let mut alive = VecDeque::with_capacity(ALIVE + PER_FRAME);
    let mut meshes = VecDeque::new();
    let mut timing = Timing::default();
    let mut memory = Vec::new();
    for frame in 0..FRAMES {
        if frame % 10 == 0 {
            let mesh = single(1, ball(20 + random.index(12) as u32, 3.0));
            meshes.push_back((frame, stage.renderer.add_mesh(&mut stage.gpu, &mesh)?));
        }
        for _ in 0..PER_FRAME {
            let spot = vec3(
                random.unit() * 60.0 - 30.0,
                random.unit() * 6.0,
                random.unit() * -50.0,
            );
            let mesh = if alive.len() % 2 == 0 {
                1
            } else {
                meshes[meshes.len() - 1].1
            };
            alive.push_back(
                stage
                    .renderer
                    .add_instance(&place(mesh, spot, 0.12, Motion::Still))?,
            );
        }
        while alive.len() > ALIVE {
            if let Some(id) = alive.pop_front() {
                stage.renderer.remove_instance(id)?;
            }
        }
        while let Some((born, mesh)) = meshes.front()
            && frame > born + ALIVE / PER_FRAME + 10
        {
            stage.renderer.remove_mesh(&mut stage.gpu, *mesh)?;
            meshes.pop_front();
        }
        stage.draw((frame >= 60).then_some(&mut timing))?;
        if frame % 100 == 99 {
            memory.push((
                stage.gpu.reserved_memory() >> 20,
                stage.gpu.pool_bytes().map(|bytes| bytes >> 10),
            ));
        }
    }
    println!("{PER_FRAME} instances added and removed a frame, {ALIVE} alive, a new mesh every 10 frames");
    timing.report(&["pool_copy", "pool_build", "animate", "tlas"]);
    println!(
        "  slowest frame on the CPU {:.3} ms",
        timing.cpu.last().copied().unwrap_or(0.0)
    );
    println!("  reserved MB, pool geometry and structures KB: {memory:?}");
    if memory
        .iter()
        .any(|(reserved, _)| reserved.abs_diff(memory[0].0) > SLACK)
    {
        return Err(Error::new("spawning.memory", "memory grows"));
    }
    stage.picture("churn").map(|_| ())
}

fn reload(stage: &mut Stage) -> Result<()> {
    let mut desc = ground();
    desc.materials.push(colored([0.8, 0.2, 0.1], 0.5));
    desc.meshes.push(single(2, ball(512, 5.0)));
    desc.instances
        .push(place(2, vec3(0.0, 1.0, 0.0), 1.0, Motion::Still));
    desc.room = SceneRoom {
        instances: 4,
        meshes: 1,
        parts: 1,
        materials: 1,
        lamps: 0,
        decals: 0,
        megabytes: 80,
        upload_megabytes: 2,
    };
    let mut reserved = Vec::with_capacity(RELOADS);
    let mut pictures = Vec::with_capacity(2);
    for round in 0..RELOADS {
        stage.load(&desc)?;
        if round == 0 || round + 1 == RELOADS {
            pictures.push(settle(stage, "reloaded")?);
        } else {
            stage.draw(None)?;
        }
        reserved.push(stage.gpu.reserved_memory() >> 20);
    }
    let everywhere = vec![true; pictures[0].len() / 4];
    let apart = difference(&pictures[0], &pictures[1], &everywhere);
    println!("reloaded {RELOADS} times, reserved MB {reserved:?}, mean difference {apart:.3}");
    if reserved
        .iter()
        .any(|megabytes| megabytes.abs_diff(reserved[0]) > SLACK)
        || apart > 1.0
    {
        return Err(Error::new(
            "spawning.reload",
            "loading a scene again leaves a trace",
        ));
    }
    Ok(())
}

fn main() -> Result<()> {
    let mut stage = Stage::new("spawning")?;
    same_picture(&mut stage)?;
    churn(&mut stage)?;
    reload(&mut stage)?;
    stage.finish()
}
