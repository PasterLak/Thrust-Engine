#[cfg(target_os = "macos")]
#[path = "../../thrust-gl/examples/support/mod.rs"]
mod support;

#[cfg(target_os = "macos")]
fn painted<C: thrust_raster::Canvas>(context: C::Context, font: Vec<u8>) -> thrust_core::Result<Vec<u8>> {
    let mut painter = thrust_raster::Painter::<C>::new(context, font, 256)?;
    painter.begin();
    painter.rect([0.0, 0.0, 400.0, 80.0], [20, 30, 45, 255]);
    painter.rect([10.0, 40.0, 200.0, 20.0], [240, 90, 30, 128]);
    painter.text(
        "Letters, Буквы 0123",
        [12.0, 8.0],
        26,
        [230, 240, 250, 255],
        380.0,
    )?;
    painter.text(
        "A long line that has to be cut",
        [12.0, 42.0],
        15,
        [255, 255, 255, 200],
        150.0,
    )?;
    let pixels = painter.picture([400, 80])?;
    if painter.problems() > 0 {
        return Err(thrust_core::Error::new(
            "compare.painter",
            "the painter reported problems",
        ));
    }
    Ok(pixels)
}

#[cfg(target_os = "macos")]
fn main() -> thrust_core::Result<()> {
    use support::gallery;
    use support::layers::{balls, shot};
    use support::scene::{Shot, shots, village, write_textures};
    use support::{Stage, cache, difference};
    use thrust_core::{Error, Result};
    use thrust_gl::OpenGl;
    use thrust_metal::{Metal, MetalConfig, MetalContext, Quality};
    use thrust_platform::{GlConfig, GlContext, GlFlavor};
    use thrust_raster::Backend;

    const LIMIT: f32 = 1.0;

    fn extra() -> [(Shot, f32); 2] {
        [(shot("plain"), 0.0), (shot("layered"), 1.0)]
    }

    fn pictures<B: Backend>(mut stage: Stage<B>, name: &str) -> Result<(String, Vec<Vec<u8>>)> {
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
        for (shot, amount) in extra() {
            stage.load(&balls(amount))?;
            (stage.eye, stage.target, stage.environment) = (shot.eye, shot.target, shot.environment);
            for _ in 0..3 {
                stage.draw(None)?;
            }
            output.push(stage.picture(&format!("{}-{name}", shot.name))?);
        }
        output.extend(gallery::pictures(&mut stage, name)?);
        let gpu = stage.renderer.device_name()?;
        println!("{name}: {gpu}");
        stage.finish()?;
        Ok((gpu, output))
    }

    let folder = cache("metal-compare")?;
    write_textures(&folder)?;
    let desktop = GlConfig {
        flavor: GlFlavor::Desktop,
        debug: false,
        vertical_sync: false,
    };
    let context = GlContext::offscreen(desktop)?;
    let quality = Quality::desktop();
    let (gpu, old) = pictures(Stage::<OpenGl>::new(folder.clone(), context, quality)?, "gl")?;
    let context = MetalContext::offscreen(MetalConfig {
        low_power: gpu.contains("Intel"),
        ..MetalConfig::default()
    })?;
    let (_, new) = pictures(Stage::<Metal>::new(folder, context, quality)?, "metal")?;
    let mut worst = 0.0f32;
    let shots = shots().into_iter().chain(extra().map(|(shot, _)| shot));
    let names: Vec<&str> = shots.map(|shot| shot.name).chain(gallery::NAMES).collect();
    for ((name, old), new) in names.iter().zip(&old).zip(&new) {
        let away = difference(old, new);
        println!("{name}: mean difference of 16 pixel tiles {away:.2} of 255");
        worst = worst.max(away);
    }
    let layered = names.len() - gallery::NAMES.len();
    let shown = difference(&new[layered - 2], &new[layered - 1]);
    println!("layers change the picture by {shown:.2}");
    if shown < 0.5 {
        return Err(Error::new("compare.layers", "material layers are not drawn"));
    }
    if let Some(font) = thrust_platform::system_font() {
        let old = painted::<thrust_gl::GlCanvas>(GlContext::offscreen(desktop)?, font.clone())?;
        let new =
            painted::<thrust_metal::MetalCanvas>(MetalContext::offscreen(MetalConfig::default())?, font)?;
        let away = old.iter().zip(&new).map(|(old, new)| old.abs_diff(*new)).max();
        println!("painter: largest difference {away:?} of 255");
        if away > Some(1) {
            return Err(Error::new("compare.painter", "the painters differ"));
        }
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
