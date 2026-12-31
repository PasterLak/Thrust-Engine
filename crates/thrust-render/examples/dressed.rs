#[path = "../../thrust-gl/examples/support/looks.rs"]
mod looks;
mod support;

use looks::{LOOKS, eight};
use support::{Stage, Timing, ball, colored, difference, floor, place, single};
use thrust_core::math::{Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_render::{MaterialId, SceneDesc, SurfaceShader};

const SETTLE: u32 = 60;
const PATHS: u32 = 300;
const MOST_APART: f32 = 6.0;
const MOST_LEFT: f32 = 0.6;
const BROKEN: &str = "void dressSurface(inout Dress dress) {\n    dress.colour = vec3(1.0);\n}";

fn scene() -> SceneDesc {
    let spot = |index: usize| vec3(index as f32 * 2.2 - 8.8, 1.0, 0.0);
    let materials = (0..LOOKS.len()).map(|_| colored([0.45; 3], 0.6)).collect();
    let mut meshes = vec![floor(0, 60.0)];
    let mut instances = vec![place(0, Vec3::ZERO)];
    for index in 1..LOOKS.len() {
        meshes.push(single(index, ball(64, 0.0)));
        instances.push(place(index, spot(index)));
    }
    SceneDesc {
        materials,
        meshes,
        instances,
        ..SceneDesc::default()
    }
}

fn shown(stage: &mut Stage, name: &str) -> Result<Vec<u8>> {
    stage.rewind();
    (0..SETTLE).try_for_each(|_| stage.draw(None))?;
    let picture = stage.picture(name)?;
    let mut timing = Timing::default();
    (0..120).try_for_each(|_| stage.draw(Some(&mut timing)))?;
    println!("{name}");
    timing.report(&["gbuffer", "gather", "lighting", "compose"]);
    Ok(picture)
}

fn refused() -> Result<()> {
    let Err(error) = Stage::dressed("dressed", &[SurfaceShader::new("broken", BROKEN)]) else {
        return Err(Error::new("dressed.broken", "a broken shader was accepted"));
    };
    let text = error.to_string();
    println!(
        "{}",
        text.lines().find(|line| line.contains("broken")).unwrap_or(&text)
    );
    Ok(())
}

fn main() -> Result<()> {
    let shaders = LOOKS.map(|((name, source), _)| SurfaceShader::new(name, source));
    let asked = |name: &str| std::env::args().any(|argument| argument == name);
    let mut stage = if asked("--without") {
        Stage::new("dressed")?
    } else {
        Stage::dressed("dressed", &shaders)?
    };
    (stage.eye, stage.target) = (vec3(0.0, 2.4, 10.5), Vec3::Y);
    stage.load(&scene())?;
    if !asked("--without") {
        refused()?;
    }
    let plain = shown(&mut stage, "plain")?;
    if asked("--without") {
        return stage.finish();
    }
    for (index, (_, values)) in LOOKS.iter().enumerate() {
        stage
            .renderer
            .dress(MaterialId(index), Some(index), eight(*values))?;
    }
    let dressed = shown(&mut stage, "looks")?;
    stage.renderer.trace_paths(true);
    (0..PATHS).try_for_each(|_| stage.draw(None))?;
    let exact = stage.picture("looks-paths")?;
    stage.renderer.trace_paths(false);
    for index in 0..LOOKS.len() {
        stage.renderer.dress(MaterialId(index), None, [0.0; 8])?;
    }
    let bare = shown(&mut stage, "undressed")?;
    let everywhere = vec![true; plain.len() / 4];
    let [change, apart, left] =
        [(&plain, &dressed), (&dressed, &exact), (&plain, &bare)].map(|(a, b)| difference(a, b, &everywhere));
    println!(
        "looks change the picture by {change:.2}, {apart:.2} from the path tracer, {left:.3} left without them"
    );
    if change < 1.0 || apart > MOST_APART || left > MOST_LEFT {
        return Err(Error::new(
            "dressed.picture",
            "own shaders do not show as they should",
        ));
    }
    stage.finish()
}
