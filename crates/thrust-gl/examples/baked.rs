mod support;

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;
use support::scene::{ball, block, placed};
use support::{SIZE, Stage, Timing, asked, cache, difference};
use thrust_asset::{AssetStore, Mesh, save_png};
use thrust_core::math::{Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_gl::{
    BakeDesc, BakedLight, Environment, Lamp, Material, MaterialId, Motion, OpenGl, Quality, SceneDesc,
    SceneMesh, View, bake,
};
use thrust_gpu::{BufferKind, Gpu, GpuConfig};
use thrust_platform::{GlConfig, GlContext, GlFlavor};

const SETTLING: u32 = 90;
const HOURS: [f32; 5] = [8.0, 9.5, 11.0, 12.5, 14.0];
const LIMIT: f32 = 20.0;
const BETTER: f32 = 0.6;

struct Shot {
    name: &'static str,
    eye: Vec3,
    target: Vec3,
    hour: f32,
}

const SHOTS: [Shot; 4] = [
    Shot {
        name: "window",
        eye: vec3(-4.6, 1.6, -2.4),
        target: vec3(-1.0, 1.1, 1.0),
        hour: 11.0,
    },
    Shot {
        name: "corner",
        eye: vec3(-1.0, 1.6, 2.4),
        target: vec3(-4.5, 1.2, -2.6),
        hour: 9.0,
    },
    Shot {
        name: "lamp",
        eye: vec3(4.6, 1.6, 2.4),
        target: vec3(1.0, 1.2, -2.0),
        hour: 11.0,
    },
    Shot {
        name: "night",
        eye: vec3(-4.6, 1.6, 2.4),
        target: vec3(1.0, 1.2, -1.2),
        hour: 0.0,
    },
];

fn daytime(hour: f32) -> Environment {
    Environment {
        hour,
        cloud_cover: 0.0,
        ..Environment::default()
    }
}

fn blocks(parts: &[(Vec3, Vec3)]) -> Mesh {
    let mut mesh = Mesh::default();
    for (low, high) in parts {
        block(&mut mesh, *low, *high, 1.0);
    }
    mesh
}

fn rooms() -> SceneDesc {
    let paint = |color: [f32; 3]| Material {
        color,
        roughness: 0.9,
        ..Material::default()
    };
    let wall = 0.2;
    let white = blocks(&[
        (vec3(-5.0, 3.0, -3.2), vec3(5.0, 3.2, 3.2)),
        (vec3(-5.0, 0.0, -3.2), vec3(5.0, 3.0, -3.0)),
        (vec3(-5.0, 0.0, 3.0), vec3(-3.8, 3.0, 3.2)),
        (vec3(-3.8, 0.0, 3.0), vec3(-1.4, 0.8, 3.2)),
        (vec3(-3.8, 2.4, 3.0), vec3(-1.4, 3.0, 3.2)),
        (vec3(-1.4, 0.0, 3.0), vec3(5.0, 3.0, 3.2)),
        (vec3(-0.1, 0.0, -3.0), vec3(0.1, 3.0, -1.8)),
        (vec3(-0.1, 2.2, -1.8), vec3(0.1, 3.0, -0.6)),
        (vec3(-0.1, 0.0, -0.6), vec3(0.1, 3.0, 3.0)),
    ]);
    let floor = blocks(&[(vec3(-5.0, -0.2, -3.2), vec3(5.0, 0.0, 3.2))]);
    let red = blocks(&[(vec3(-5.0 - wall, 0.0, -3.2), vec3(-5.0, 3.0, 3.2))]);
    let green = blocks(&[(vec3(5.0, 0.0, -3.2), vec3(5.0 + wall, 3.0, 3.2))]);
    let boxes = blocks(&[
        (vec3(-3.6, 0.0, -1.6), vec3(-2.2, 0.75, -0.6)),
        (vec3(2.0, 0.0, -2.2), vec3(3.2, 1.1, -1.4)),
        (vec3(1.2, 0.0, 1.0), vec3(1.9, 0.5, 1.7)),
    ]);
    let ground = blocks(&[(vec3(-60.0, -1.0, -60.0), vec3(60.0, -0.25, 60.0))]);
    let parts = vec![
        (MaterialId(0), white),
        (MaterialId(1), floor),
        (MaterialId(2), red),
        (MaterialId(3), green),
        (MaterialId(4), boxes),
        (MaterialId(5), ground),
    ];
    let single = |material, mesh| SceneMesh {
        parts: vec![(material, mesh)],
        ..SceneMesh::default()
    };
    SceneDesc {
        materials: vec![
            paint([0.75, 0.73, 0.7]),
            paint([0.42, 0.28, 0.16]),
            paint([0.7, 0.1, 0.07]),
            paint([0.1, 0.45, 0.12]),
            paint([0.5, 0.5, 0.55]),
            paint([0.2, 0.24, 0.12]),
        ],
        meshes: vec![
            SceneMesh {
                parts,
                ..SceneMesh::default()
            },
            single(MaterialId(0), ball(32)),
        ],
        instances: vec![
            placed(0, Vec3::ZERO, 0.0, 1.0, Motion::Still),
            placed(1, vec3(-2.9, 1.1, -1.1), 0.0, 0.35, Motion::Still),
            placed(1, vec3(2.6, 1.45, -1.8), 0.0, 0.35, Motion::Still),
        ],
        lamps: vec![Lamp {
            position: vec3(2.6, 2.5, 0.2),
            radius: 12.0,
            color: vec3(1.0, 0.8, 0.55) * 1.6,
            ..Lamp::default()
        }],
        ..SceneDesc::default()
    }
}

fn traced(desc: &SceneDesc, folder: &Path) -> Result<Vec<Vec<u8>>> {
    let store = Arc::new(AssetStore::folder(folder, folder));
    let validation = asked("--validation");
    let mut gpu = Gpu::new(GpuConfig { validation }, None::<&thrust_platform::Window>)?;
    let config = thrust_render::RendererConfig {
        output: SIZE,
        target_milliseconds: 100.0,
        fixed_scale: Some(1.0),
    };
    let mut renderer = thrust_render::Renderer::new(&mut gpu, &config, &store)?;
    renderer.load_scene(&mut gpu, desc, &store)?;
    let bytes = SIZE[0] as usize * SIZE[1] as usize * 4;
    let readback = gpu.create_buffer(bytes as u64, BufferKind::Readback)?;
    let mut pictures = Vec::new();
    for shot in &SHOTS {
        for frame in 0..SETTLING {
            let view = View {
                eye: shot.eye,
                forward: (shot.target - shot.eye).normalize(),
                vertical_fov: 0.9,
                time: frame as f32 / 60.0,
                delta: 1.0 / 60.0,
                reset: frame == 0,
                debug: 0,
            };
            let mut commands = renderer.render(&mut gpu, &view, &daytime(shot.hour))?;
            if frame + 1 == SETTLING {
                commands.copy_to_buffer(renderer.screen(), readback)?;
            }
            commands.submit()?;
        }
        gpu.wait_idle()?;
        let pixels = gpu.read(readback, bytes)?;
        save_png(&folder.join(format!("{}-traced.png", shot.name)), SIZE, &pixels)?;
        pictures.push(pixels);
    }
    println!("Vulkan validation messages: {}", gpu.validation_messages());
    Ok(pictures)
}

fn drawn(stage: &mut Stage<OpenGl>, desc: &SceneDesc, suffix: &str) -> Result<Vec<Vec<u8>>> {
    stage.load(desc)?;
    let mut pictures = Vec::new();
    for shot in &SHOTS {
        (stage.eye, stage.target, stage.environment) = (shot.eye, shot.target, daytime(shot.hour));
        stage.frame = 0;
        while stage.frame + 1 < SETTLING {
            stage.draw(None)?;
        }
        pictures.push(stage.picture(&format!("{}-{suffix}", shot.name))?);
        let mut timing = Timing::default();
        while timing.cpu.len() < 200 {
            stage.draw(Some(&mut timing))?;
        }
        timing.report(&format!("{} {suffix}", shot.name));
    }
    Ok(pictures)
}

fn passing_day(stage: &mut Stage<OpenGl>) -> Result<()> {
    (stage.eye, stage.target) = (SHOTS[0].eye, SHOTS[0].target);
    let mut timing = Timing::default();
    for step in 0..600 {
        stage.environment = daytime(8.0 + step as f32 * 0.01);
        stage.draw((step > 5).then_some(&mut timing))?;
    }
    timing.report("six hours in ten seconds");
    Ok(())
}

fn main() -> Result<()> {
    let folder = cache("gl-baked")?;
    let mut desc = rooms();
    let options = BakeDesc {
        low: vec3(-5.8, -0.6, -3.8),
        high: vec3(5.8, 3.8, 3.8),
        cell: 0.4,
        suns: HOURS.map(|hour| daytime(hour).sky().light).to_vec(),
        ..BakeDesc::default()
    };
    let start = Instant::now();
    let light = bake(&desc, &AssetStore::folder(&folder, &folder), &options)?;
    println!(
        "{} probes in {:.2} s, {} KB",
        light.probes(),
        start.elapsed().as_secs_f32(),
        light.bytes() / 1024
    );
    let light = BakedLight::from_bytes(&light.to_bytes())?;
    let context = GlContext::offscreen(GlConfig {
        flavor: if asked("--es") {
            GlFlavor::Embedded
        } else {
            GlFlavor::Desktop
        },
        debug: true,
        vertical_sync: false,
    })?;
    let quality = Quality {
        roofs: true,
        lamp_shadows: 6,
        ..Quality::desktop()
    };
    let mut stage = Stage::<OpenGl>::new(folder.clone(), context, quality)?;
    let plain = drawn(&mut stage, &desc, "plain")?;
    desc.baked = Some(Arc::new(light));
    let baked = drawn(&mut stage, &desc, "baked")?;
    passing_day(&mut stage)?;
    stage.finish()?;
    drop(stage);
    desc.baked = None;
    let traced = traced(&desc, &folder)?;
    let (mut before, mut after) = (0.0f32, 0.0f32);
    for (index, shot) in SHOTS.iter().enumerate() {
        let [plain, baked] = [&plain, &baked].map(|pictures| difference(&pictures[index], &traced[index]));
        println!(
            "{}: {plain:.1} of 255 away from the traced picture, baked {baked:.1}",
            shot.name
        );
        (before, after) = (before + plain, after + baked);
    }
    let count = SHOTS.len() as f32;
    if after > LIMIT * count || after > before * BETTER {
        return Err(Error::new(
            "baked.picture",
            "baked light is far from the traced picture",
        ));
    }
    Ok(())
}
