#[cfg(target_os = "macos")]
#[path = "../../thrust-gl/examples/support/mod.rs"]
mod support;

#[cfg(target_os = "macos")]
fn main() -> thrust_core::Result<()> {
    use support::scene::{shots, village, write_textures};
    use support::{Stage, cache, difference};
    use thrust_core::{Error, Result};
    use thrust_gl::OpenGl;
    use thrust_metal::{Metal, MetalConfig, MetalContext, Quality};
    use thrust_platform::{GlConfig, GlContext, GlFlavor};
    use thrust_raster::Backend;

    const LIMIT: f32 = 1.0;

    fn pictures<B: Backend>(mut stage: Stage<B>, name: &str) -> Result<Vec<Vec<u8>>> {
        stage.load(&village(20_000, 600))?;
        let mut output = Vec::new();
        for shot in shots() {
            (stage.eye, stage.target, stage.environment) = (shot.eye, shot.target, shot.environment);
            stage.frame = 0;
            for _ in 0..3 {
                stage.draw(None)?;
            }
            output.push(stage.picture(&format!("{}-{name}", shot.name))?);
        }
        stage.finish()?;
        Ok(output)
    }

    let folder = cache("metal-compare")?;
    write_textures(&folder)?;
    let context = GlContext::offscreen(GlConfig {
        flavor: GlFlavor::Desktop,
        debug: false,
        vertical_sync: false,
    })?;
    let quality = Quality::desktop();
    let old = pictures(Stage::<OpenGl>::new(folder.clone(), context, quality)?, "gl")?;
    let context = MetalContext::offscreen(MetalConfig::default())?;
    let new = pictures(Stage::<Metal>::new(folder, context, quality)?, "metal")?;
    let mut worst = 0.0f32;
    for ((shot, old), new) in shots().iter().zip(&old).zip(&new) {
        let away = difference(old, new);
        println!(
            "{}: mean difference of 16 pixel tiles {away:.2} of 255",
            shot.name
        );
        worst = worst.max(away);
    }
    if worst > LIMIT {
        return Err(Error::new(
            "compare.picture",
            "the Metal picture is far from the OpenGL one",
        ));
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("Metal needs macOS");
}
