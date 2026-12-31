extern crate thrust_render as thrust_raster;

mod support;
#[allow(dead_code)]
#[path = "../../thrust-gl/examples/support/scene.rs"]
mod village;

use support::{Stage, Timing, colored, cube, difference, floor, place};
use thrust_core::math::{Affine3A, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_render::{Instance, Lighting, MeshId, SceneDesc, Settings, Shadows};

const SETTLED: usize = 120;
const WARMUP: usize = 60;
const MEASURED: usize = 240;
const BESIDE: [usize; 2] = [420, 420];
const WIDTH: usize = support::SIZE[0] as usize;

fn scene() -> SceneDesc {
    let block = |mesh, middle: Vec3, size: Vec3| {
        Instance::new(
            MeshId(mesh),
            Affine3A::from_scale_rotation_translation(size, Default::default(), middle),
        )
    };
    SceneDesc {
        materials: vec![
            colored([0.75, 0.75, 0.75], 0.95),
            colored([0.85, 0.06, 0.04], 0.95),
            colored([0.08, 0.6, 0.12], 0.95),
        ],
        meshes: vec![floor(0, 40.0), cube(0), cube(1), cube(2)],
        instances: vec![
            place(0, Vec3::ZERO),
            block(2, vec3(-3.0, 1.5, 0.0), vec3(0.4, 3.0, 8.0)),
            block(3, vec3(3.0, 0.5, -1.0), vec3(1.0, 1.0, 1.0)),
            block(1, vec3(0.5, 0.4, 1.5), vec3(0.8, 0.8, 0.8)),
        ],
        ..SceneDesc::default()
    }
}

fn settled(stage: &mut Stage, name: &str, settings: Settings) -> Result<Vec<u8>> {
    stage.renderer.apply(&mut stage.gpu, settings)?;
    stage.rewind();
    for _ in 0..SETTLED {
        stage.draw(None)?;
    }
    stage.picture(name)
}

fn redness(pixels: &[u8], [x, y]: [usize; 2]) -> f32 {
    let mut sums = [0.0f32; 2];
    for row in y..y + 24 {
        for column in x..x + 24 {
            let at = (row * WIDTH + column) * 4;
            sums[0] += f32::from(pixels[at]);
            sums[1] += f32::from(pixels[at + 1]);
        }
    }
    sums[0] / sums[1].max(1.0)
}

fn cost(stage: &mut Stage, settings: Settings) -> Result<()> {
    stage.renderer.apply(&mut stage.gpu, settings)?;
    let (eye, mut timing) = (stage.eye, Timing::default());
    for step in 0..WARMUP + MEASURED {
        stage.eye.x = eye.x + (step as f32 * 0.05).sin();
        stage.draw((step >= WARMUP).then_some(&mut timing))?;
    }
    stage.eye = eye;
    timing.report(&["bounce", "shade"]);
    Ok(())
}

fn compared(stage: &mut Stage, name: &str) -> Result<[Vec<u8>; 3]> {
    let shadows = Shadows::Mapped;
    let plain = Settings {
        lighting: Lighting::Direct { shadows },
        ..Settings::simple()
    };
    let bouncing = Settings {
        global_illumination: 1,
        ..plain
    };
    println!("{name}: without and with bounced light");
    let without = settled(stage, &format!("{name}-without"), plain)?;
    let with = settled(stage, &format!("{name}-with"), bouncing)?;
    let traced = settled(stage, &format!("{name}-traced"), Settings::default())?;
    cost(stage, plain)?;
    cost(stage, bouncing)?;
    let all = vec![true; traced.len() / 4];
    let apart = [&without, &with].map(|picture| difference(picture, &traced, &all));
    println!(
        "  difference from rays: {:.2} and {:.2} of 255",
        apart[0], apart[1]
    );
    if apart[1] > apart[0] {
        return Err(Error::new(
            "bounce.light",
            "bounced light leads away from the traced picture",
        ));
    }
    Ok([without, with, traced])
}

fn main() -> Result<()> {
    let mut stage = Stage::new("bounce")?;
    stage.load(&scene())?;
    (stage.eye, stage.target) = (vec3(3.5, 2.6, 6.5), vec3(-1.2, 0.4, 0.0));
    let red = compared(&mut stage, "wall")?.map(|picture| redness(&picture, BESIDE));
    println!("  red over green beside the wall: {red:.3?}");
    if red[1] < red[0] * 1.03 {
        return Err(Error::new("bounce.light", "the wall does not colour the floor"));
    }
    village::write_textures(&stage.folder)?;
    stage.load(&village::village(20_000, 600))?;
    let [street, ..] = village::shots();
    (stage.eye, stage.target, stage.environment) = (street.eye, street.target, street.environment);
    compared(&mut stage, street.name)?;
    stage.finish()
}
