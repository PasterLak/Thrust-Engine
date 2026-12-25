use std::f32::consts::{PI, TAU};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use thrust_asset::{AssetStore, Mesh, Vertex, encode_normal, save_png};
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_gpu::{BufferKind, Gpu, GpuConfig};
use thrust_render::{
    Environment, Instance, Lighting, Material, MaterialFlags, Motion, NEUTRAL_TINT, Renderer, RendererConfig,
    SceneDesc, SceneMesh, Settings, Shadows, View, Visibility,
};

const SPACING: f32 = 4.0;
const WARMUP: u32 = 600;
const FRAMES: u32 = 1200;
const COLORS: [[f32; 3]; 5] = [
    [0.7, 0.3, 0.2],
    [0.2, 0.5, 0.7],
    [0.6, 0.6, 0.3],
    [0.5, 0.5, 0.5],
    [0.25, 0.32, 0.2],
];

fn ball(rings: u32, bumps: f32) -> Mesh {
    let mut mesh = Mesh::default();
    let columns = rings * 2;
    for ring in 0..=rings {
        for column in 0..=columns {
            let (v, u) = (ring as f32 / rings as f32, column as f32 / columns as f32);
            let (up, around) = (v * PI, u * TAU);
            let normal = vec3(up.sin() * around.cos(), up.cos(), up.sin() * around.sin());
            let reach = 1.0 + 0.1 * (around * bumps).sin() * up.sin();
            mesh.vertices.push(Vertex {
                position: (normal * reach).to_array(),
                normal: encode_normal(normal.to_array()),
                uv: [u, v],
            });
        }
    }
    for ring in 0..rings {
        for column in 0..columns {
            let corner = ring * (columns + 1) + column;
            let below = corner + columns + 1;
            mesh.indices
                .extend([corner, corner + 1, below, corner + 1, below + 1, below]);
        }
    }
    mesh
}

fn ground() -> Mesh {
    let mut mesh = Mesh::default();
    for [x, z] in [
        [-2000.0, -2000.0],
        [2000.0, -2000.0],
        [-2000.0, 2000.0],
        [2000.0, 2000.0],
    ] {
        mesh.vertices.push(Vertex {
            position: [x, 0.0, z],
            normal: encode_normal([0.0, 1.0, 0.0]),
            uv: [x, z],
        });
    }
    mesh.indices.extend([0, 2, 1, 1, 2, 3]);
    mesh
}

fn place(index: usize, count: usize, time: f32) -> Affine3A {
    let side = (count as f32).sqrt().ceil() as usize;
    let half = side as f32 * SPACING * 0.5;
    let bob = if time > 0.0 {
        (time * 2.0 + index as f32).sin() * 0.5
    } else {
        0.0
    };
    let (x, z) = ((index % side) as f32, (index / side) as f32);
    Affine3A::from_rotation_translation(
        Quat::from_rotation_y(index as f32 + time),
        vec3(x * SPACING - half + bob, 1.0, z * SPACING - half),
    )
}

fn scene(count: usize, moving: bool) -> SceneDesc {
    let materials = COLORS
        .iter()
        .map(|color| Material {
            color: *color,
            ..Material::default()
        })
        .collect();
    let mesh = |material, shape| SceneMesh {
        parts: vec![(material, shape)],
        flexible: false,
    };
    let mut meshes: Vec<_> = (0..4)
        .map(|kind| mesh(kind, ball(10, 2.0 + kind as f32)))
        .collect();
    meshes.push(mesh(4, ground()));
    let instance = |mesh, transform| Instance {
        mesh,
        transform,
        visibility: Visibility::Solid,
        motion: Motion::Still,
    };
    let still = if moving { 0 } else { count };
    let mut instances = vec![instance(4, Affine3A::IDENTITY)];
    instances.extend((0..still).map(|index| instance(index * 7 % 4, place(index, count, 0.0))));
    SceneDesc {
        materials,
        meshes,
        instances,
        crowd: count - still,
        ..SceneDesc::default()
    }
}

fn view(time: f32, [now, delta]: [f32; 2], reset: bool) -> View {
    let yaw = (-90.0 + (time * 0.2).sin() * 20.0).to_radians();
    let pitch = -32f32.to_radians();
    View {
        eye: vec3((time * 0.3).sin() * 40.0, 60.0, 80.0 + (time * 0.3).cos() * 40.0),
        forward: Vec3::new(pitch.cos() * yaw.cos(), pitch.sin(), pitch.cos() * yaw.sin()),
        vertical_fov: 50f32.to_radians(),
        time: now,
        delta,
        reset,
        debug: 0,
    }
}

fn choice(turn: u32) -> Settings {
    let simple = Settings {
        scale: Some(1.0),
        ..Settings::simple()
    };
    match turn % 5 {
        0 => Settings {
            scale: Some(1.0),
            ..Settings::default()
        },
        1 => simple,
        2 => Settings {
            lighting: Lighting::Direct {
                shadows: Shadows::Traced,
            },
            ..simple
        },
        3 => Settings {
            traced_reflections: true,
            ..simple
        },
        _ => Settings {
            lighting: Lighting::Direct {
                shadows: Shadows::None,
            },
            ..simple
        },
    }
}

fn main() -> Result<()> {
    let born = Instant::now();
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let count = arguments
        .first()
        .and_then(|count| count.parse().ok())
        .unwrap_or(2000);
    let moving = arguments.iter().any(|argument| argument == "moving");
    let traced = arguments.iter().any(|argument| argument == "traced");
    let validation = arguments.iter().any(|argument| argument == "--validation");
    let switching = arguments.iter().any(|argument| argument == "switch");
    let picture = arguments.iter().find(|argument| argument.ends_with(".png"));
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.cache/crowd");
    std::fs::create_dir_all(&root).map_err(Error::wrap("compare.cache", root.display()))?;
    let store = Arc::new(AssetStore::folder(&root, &root));
    let window = None::<&thrust_platform::Window>;
    let mut gpu = if arguments.iter().any(|argument| argument == "rayless") {
        Gpu::without_rays(GpuConfig { validation }, window)?
    } else {
        Gpu::new(GpuConfig { validation }, window)?
    };
    let config = RendererConfig {
        output: [1600, 900],
        target_milliseconds: 100.0,
        fixed_scale: Some(1.0),
    };
    let mut renderer = Renderer::prepare(&mut gpu, &config, &store, MaterialFlags::TEXTURED)?;
    gpu.finish_pipelines()?;
    let base = if traced {
        Settings::default()
    } else {
        Settings::simple()
    };
    renderer.apply(
        &mut gpu,
        Settings {
            raster: true,
            scale: Some(1.0),
            ..base
        },
    )?;
    renderer.load_scene(&mut gpu, &scene(count, moving), &store)?;
    renderer.shadow_range([1.0, 420.0]);
    let pipelines = gpu.pipeline_progress();
    println!(
        "ready after {:.2} s, {} of {} pipelines compiled",
        born.elapsed().as_secs_f32(),
        pipelines.compiled(),
        pipelines.counts()[1]
    );
    let environment = Environment {
        hour: 12.0,
        cloud_cover: 0.0,
        rain: 0.0,
        wetness: 0.0,
        wind: 0.0,
        wind_heading: [1.0, 0.0],
        mist: 0.0,
        sun: Some(vec3(0.5, 0.8, 0.35)),
        ..Environment::default()
    };
    let bytes = 1600 * 900 * 4;
    let readback = gpu.create_buffer(bytes as u64, BufferKind::Readback)?;
    let mut passes: Vec<(&str, f32)> = Vec::new();
    let (mut cpu, mut waited) = (0.0, 0.0);
    let mut begin = Instant::now();
    let mut last = begin;
    for frame in 0..WARMUP + FRAMES {
        if frame == WARMUP {
            begin = Instant::now();
        }
        if switching && frame % 40 == 39 {
            renderer.apply(&mut gpu, choice(frame / 40))?;
        }
        let time = frame as f32 / 60.0;
        let start = Instant::now();
        let delta = start.duration_since(last).as_secs_f32();
        last = start;
        if let Some(mut crowd) = renderer.crowd().filter(|_| moving) {
            for index in 0..count {
                crowd.place(index, index * 7 % 4, &place(index, count, time), NEUTRAL_TINT);
            }
            crowd.trim(count);
        }
        let screen = renderer.screen();
        let mut commands = renderer.render(
            &mut gpu,
            &view(time, [born.elapsed().as_secs_f32(), delta], frame == 0),
            &environment,
        )?;
        if let Some(path) = picture.filter(|_| frame == 60) {
            commands.copy_to_buffer(screen, readback)?;
            commands.submit()?;
            let mut pixels = gpu.read(readback, bytes)?;
            pixels
                .iter_mut()
                .skip(3)
                .step_by(4)
                .for_each(|alpha| *alpha = 255);
            save_png(Path::new(path), renderer.output(), &pixels)?;
        } else {
            commands.submit()?;
        }
        if frame < WARMUP {
            continue;
        }
        let stats = renderer.stats();
        waited += stats.wait_milliseconds;
        cpu += start.elapsed().as_secs_f32() * 1000.0 - stats.wait_milliseconds;
        for pass in stats.passes {
            match passes.iter_mut().find(|(name, _)| *name == pass.name) {
                Some((_, total)) => *total += pass.milliseconds,
                None => passes.push((pass.name, pass.milliseconds)),
            }
        }
    }
    let share = 1.0 / FRAMES as f32;
    let elapsed = begin.elapsed().as_secs_f32() * 1000.0 * share;
    passes.sort_by(|left, right| right.1.total_cmp(&left.1));
    let total: f32 = passes.iter().map(|(_, total)| total * share).sum();
    let detail: Vec<_> = passes
        .iter()
        .take(9)
        .map(|(name, total)| format!("{name} {:.2}", total * share))
        .collect();
    println!(
        "new {count} {}: frame {elapsed:.3} cpu {:.3} wait {:.3} gpu {total:.3} ({}) validation {}",
        if moving { "moving" } else { "still" },
        cpu * share,
        waited * share,
        detail.join(" "),
        gpu.validation_messages()
    );
    Ok(())
}
