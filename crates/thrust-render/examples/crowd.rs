use std::f32::consts::{PI, TAU};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use thrust_asset::{AssetStore, Mesh, Vertex, encode_normal};
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_gpu::{Gpu, GpuConfig};
use thrust_render::{
    Environment, Instance, Material, Motion, Renderer, RendererConfig, SceneDesc, SceneMesh, Settings, View,
    Visibility,
};

const SIDE: usize = 316;
const RINGS: u32 = 10;
const SPACING: f32 = 2.5;
const WARMUP: u32 = 40;
const FRAMES: u32 = 200;
const PRIMARY: [&str; 6] = ["clear", "clusters", "raster", "pyramid", "gbuffer", "animate"];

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

fn scene() -> SceneDesc {
    let colors = [[0.7, 0.3, 0.2], [0.2, 0.5, 0.7], [0.6, 0.6, 0.3], [0.5, 0.5, 0.5]];
    let materials: Vec<_> = colors
        .iter()
        .map(|color| Material {
            color: *color,
            ..Material::default()
        })
        .collect();
    let meshes = (0..materials.len())
        .map(|material| SceneMesh {
            parts: vec![(material, ball(RINGS, 2.0 + material as f32))],
            flexible: false,
            reach: 0.0,
        })
        .collect();
    let half = SIDE as f32 * SPACING * 0.5;
    let instances = (0..SIDE * SIDE + 144)
        .map(|index| {
            let (x, z) = ((index % SIDE) as f32, (index / SIDE) as f32);
            let turn = Quat::from_rotation_y(index as f32);
            Instance {
                mesh: index * 7 % 4,
                transform: Affine3A::from_rotation_translation(
                    turn,
                    vec3(x * SPACING - half, 0.0, z * SPACING - half),
                ),
                visibility: Visibility::Solid,
                motion: Motion::Still,
            }
        })
        .collect();
    SceneDesc {
        materials,
        meshes,
        instances,
        ..SceneDesc::default()
    }
}

fn measure(gpu: &mut Gpu, renderer: &mut Renderer) -> Result<()> {
    let environment = Environment {
        hour: 12.0,
        cloud_cover: 0.2,
        rain: 0.0,
        wetness: 0.0,
        wind: 0.2,
        wind_heading: [1.0, 0.0],
        mist: 0.0,
        ..Environment::default()
    };
    let mut cpu = Vec::new();
    let mut passes: Vec<(&str, f32)> = Vec::new();
    for frame in 0..WARMUP + FRAMES {
        let time = frame as f32 / 60.0;
        let view = View {
            eye: vec3(time * 3.0, 4.0, time * 2.0),
            forward: Vec3::new((time * 0.4).cos(), -0.12, (time * 0.4).sin()).normalize(),
            vertical_fov: 1.1,
            time,
            delta: 1.0 / 60.0,
            reset: frame == 0,
            debug: 0,
        };
        let start = Instant::now();
        renderer.render(gpu, &view, &environment)?.submit()?;
        if frame < WARMUP {
            continue;
        }
        let stats = renderer.stats();
        cpu.push(start.elapsed().as_secs_f32() * 1000.0 - stats.wait_milliseconds);
        for pass in stats.passes.iter().filter(|pass| PRIMARY.contains(&pass.name)) {
            match passes.iter_mut().find(|(name, _)| *name == pass.name) {
                Some((_, total)) => *total += pass.milliseconds,
                None => passes.push((pass.name, pass.milliseconds)),
            }
        }
    }
    cpu.sort_unstable_by(f32::total_cmp);
    let total: f32 = passes.iter().map(|(_, total)| total / FRAMES as f32).sum();
    let detail: Vec<_> = passes
        .iter()
        .map(|(name, total)| format!("{name} {:.2}", total / FRAMES as f32))
        .collect();
    println!("  gpu {total:.2} ms: {}", detail.join(", "));
    println!("  cpu median {:.3} ms", cpu[cpu.len() / 2]);
    Ok(())
}

fn main() -> Result<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.cache/crowd");
    std::fs::create_dir_all(&root).map_err(Error::wrap("crowd.cache", root.display()))?;
    let store = Arc::new(AssetStore::folder(&root, &root));
    let validation = std::env::args().any(|argument| argument == "--validation");
    let mut gpu = Gpu::new(GpuConfig { validation }, None::<&thrust_platform::Window>)?;
    let config = RendererConfig {
        output: [2560, 1440],
        target_milliseconds: 100.0,
        fixed_scale: Some(1.0),
    };
    let mut renderer = Renderer::new(&mut gpu, &config, &store)?;
    renderer.load_scene(&mut gpu, &scene(), &store)?;
    for raster in [true, false] {
        renderer.apply(
            &mut gpu,
            Settings {
                raster,
                scale: Some(1.0),
                ..Settings::default()
            },
        )?;
        println!("100000 instances at 2560x1440, raster {raster}");
        measure(&mut gpu, &mut renderer)?;
    }
    println!("validation messages: {}", gpu.validation_messages());
    Ok(())
}
