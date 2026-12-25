mod support;

use std::path::Path;
use std::sync::Arc;
use support::scene::{Shot, shots, village, write_textures};
use support::{SIZE, Stage, asked, cache, difference};
use thrust_asset::{AssetStore, save_png};
use thrust_core::{Error, Result};
use thrust_gl::{OpenGl, Quality, SceneDesc, View};
use thrust_gpu::{BufferKind, Gpu, GpuConfig};
use thrust_platform::{GlConfig, GlContext, GlFlavor};

const SETTLING: u32 = 40;
const LIMIT: f32 = 28.0;

fn traced(desc: &SceneDesc, shots: &[Shot], folder: &Path) -> Result<Vec<Vec<u8>>> {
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
    let readback = gpu.create_buffer(u64::from(SIZE[0] * SIZE[1] * 4), BufferKind::Readback)?;
    let mut pictures = Vec::new();
    for shot in shots {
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
            let mut commands = renderer.render(&mut gpu, &view, &shot.environment)?;
            if frame + 1 == SETTLING {
                commands.copy_to_buffer(renderer.screen(), readback)?;
            }
            commands.submit()?;
        }
        gpu.wait_idle()?;
        let pixels = gpu.read(readback, SIZE[0] as usize * SIZE[1] as usize * 4)?;
        save_png(&folder.join(format!("{}-traced.png", shot.name)), SIZE, &pixels)?;
        pictures.push(pixels);
    }
    println!("Vulkan validation messages: {}", gpu.validation_messages());
    Ok(pictures)
}

fn main() -> Result<()> {
    let folder = cache("gl-village")?;
    write_textures(&folder)?;
    let (desc, shots) = (village(20_000, 600), shots());
    let context = GlContext::offscreen(GlConfig {
        flavor: GlFlavor::Desktop,
        debug: true,
        vertical_sync: false,
    })?;
    let mut stage = Stage::<OpenGl>::new(folder.clone(), context, Quality::desktop())?;
    stage.load(&desc)?;
    let mut drawn = Vec::new();
    for shot in &shots {
        (stage.eye, stage.target, stage.environment) = (shot.eye, shot.target, shot.environment);
        stage.frame = 0;
        while stage.frame + 1 < SETTLING {
            stage.draw(None)?;
        }
        drawn.push(stage.picture(&format!("{}-gl-desktop", shot.name))?);
    }
    stage.finish()?;
    drop(stage);
    let traced = traced(&desc, &shots, &folder)?;
    let mut worst = 0.0f32;
    for ((shot, drawn), traced) in shots.iter().zip(&drawn).zip(&traced) {
        let away = difference(drawn, traced);
        println!(
            "{}: mean difference of 16 pixel tiles {away:.1} of 255",
            shot.name
        );
        worst = worst.max(away);
    }
    if worst > LIMIT {
        return Err(Error::new(
            "compare.picture",
            "the OpenGL picture is far from the traced one",
        ));
    }
    Ok(())
}
