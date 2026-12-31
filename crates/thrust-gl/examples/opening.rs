mod support;

use std::sync::Arc;
use std::time::Instant;
use support::scene::{ball, block, placed};
use support::{SIZE, asked, cache};
use thrust_asset::{AssetStore, Mesh};
use thrust_core::math::{Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_gl::{
    Environment, Material, MaterialId, Motion, Quality, Renderer, RendererConfig, SceneDesc, SceneHost,
    SceneMesh, View,
};
use thrust_platform::{GlConfig, GlContext, GlFlavor};

const FRAMES: usize = 120;

fn scene() -> SceneDesc {
    let mut ground = Mesh::default();
    block(&mut ground, vec3(-30.0, -1.0, -30.0), vec3(30.0, 0.0, 30.0), 1.0);
    let single = |material, mesh| SceneMesh {
        parts: vec![(material, mesh)],
        flexible: false,
    };
    SceneDesc {
        materials: vec![Material::default(), Material::default()],
        meshes: vec![single(MaterialId(0), ground), single(MaterialId(1), ball(32))],
        instances: vec![
            placed(0, Vec3::ZERO, 0.0, 1.0, Motion::Still),
            placed(1, vec3(0.0, 0.8, 0.0), 0.0, 0.8, Motion::Still),
        ],
        ..SceneDesc::default()
    }
}

fn main() -> Result<()> {
    let begun = Instant::now();
    let spent = || begun.elapsed().as_secs_f64() * 1e3;
    let asked_context = GlConfig {
        flavor: if asked("--es") {
            GlFlavor::Embedded
        } else {
            GlFlavor::Desktop
        },
        debug: asked("--debug"),
        vertical_sync: false,
    };
    let context = GlContext::offscreen(asked_context)?;
    let opened = spent();
    let config = RendererConfig {
        output: SIZE,
        quality: Quality::desktop(),
        coding: None,
    };
    let mut renderer: Renderer = Renderer::new(context, &config)?;
    let made = spent();
    let folder = cache("opening")?;
    let store = Arc::new(AssetStore::folder(&folder, &folder));
    renderer.load_scene(&scene(), &store)?;
    let loaded = spent();
    let eye = vec3(0.0, 2.0, 6.0);
    let view = |time: f32| View {
        eye,
        forward: (-eye).normalize(),
        vertical_fov: 0.8,
        time,
        delta: 1.0 / 60.0,
        reset: false,
        debug: 0,
    };
    let mut frames = Vec::with_capacity(FRAMES);
    for frame in 0..FRAMES {
        let start = spent();
        renderer.render(&view(frame as f32 / 60.0), &Environment::default())?;
        renderer.wait_idle()?;
        renderer.present()?;
        frames.push(spent() - start);
    }
    let first = loaded + frames[0];
    let slowest = frames[1..].iter().copied().fold(0.0, f64::max);
    let long = frames[1..].iter().filter(|frame| **frame > 16.0).count();
    let all: f64 = frames.iter().sum();
    if asked("--frames") {
        let shown: Vec<_> = frames.iter().map(|frame| format!("{frame:.0}")).collect();
        println!("{}", shown.join(" "));
    }
    println!("{FRAMES} pictures in {all:.0} ms, {long} of them over 16 ms");
    println!(
        "context {opened:.0} ms, renderer {:.0} ms, scene {:.0} ms, first picture after {first:.0} ms, slowest later frame {slowest:.1} ms",
        made - opened,
        loaded - made
    );
    let bare = Quality {
        normal_maps: false,
        ..config.quality
    };
    for quality in [bare, config.quality, bare] {
        renderer.change_quality(quality)?;
        renderer.load_scene(&scene(), &store)?;
        renderer.render(&view(0.0), &Environment::default())?;
    }
    renderer.wait_idle()?;
    let problems = renderer.problems()?;
    drop(renderer);
    drop(Renderer::new(GlContext::offscreen(asked_context)?, &config)?);
    if problems > 0 {
        return Err(Error::new("opening.frame", "OpenGL reported problems"));
    }
    Ok(())
}
