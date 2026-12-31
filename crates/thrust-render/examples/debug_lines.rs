mod support;

use std::f32::consts::TAU;
use support::{Stage, Timing, changed, colored, difference, floor};
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_render::{Instance, Lines, MeshId, Motion, SceneDesc, Visibility};

const FRAMES: u32 = 200;
const MANY: usize = 20_000;
const YELLOW: [u8; 4] = [255, 210, 40, 255];
const CYAN: [u8; 4] = [60, 220, 240, 255];
const WHITE: [u8; 4] = [255; 4];

fn ground() -> Instance {
    Instance {
        mesh: MeshId(0),
        transform: Affine3A::IDENTITY,
        visibility: Visibility::Solid,
        motion: Motion::Still,
    }
}

fn shapes(lines: &mut Lines) {
    let turned = Affine3A::from_rotation_translation(Quat::from_rotation_y(0.5), vec3(-2.6, 1.0, 0.0));
    lines.cuboid(&turned, Vec3::splat(0.9), YELLOW);
    lines.sphere(vec3(0.0, 1.0, 0.0), 1.0, CYAN);
    lines.axes(&Affine3A::from_translation(vec3(2.6, 0.2, 0.0)), 1.6);
    lines
        .width(4.0)
        .arrow(vec3(-4.0, 0.1, 3.0), vec3(4.0, 0.1, 3.0), WHITE);
    let wave = |step: i32| vec3(step as f32 * 0.1, 3.0 + (step as f32 * 0.3).sin() * 0.3, -1.0);
    lines.width(2.0).path((-40..=40).map(wave), [255, 90, 160, 200]);
    lines.width(1.5).cuboid(
        &Affine3A::from_translation(vec3(0.0, -1.0, 0.0)),
        Vec3::ONE,
        WHITE,
    );
}

fn many(lines: &mut Lines) {
    for index in 0..MANY {
        let turn = index as f32 / MANY as f32 * TAU * 40.0;
        let ring = 1.0 + index as f32 / MANY as f32 * 4.0;
        let from = vec3(turn.cos() * ring, 0.2, turn.sin() * ring);
        lines.line(from, from + Vec3::Y * 0.6, CYAN);
    }
}

fn run(stage: &mut Stage, draw: fn(&mut Lines)) -> Result<Timing> {
    let mut timing = Timing::default();
    for frame in 0..FRAMES {
        draw(stage.renderer.lines());
        stage.draw((frame >= 20).then_some(&mut timing))?;
    }
    Ok(timing)
}

fn main() -> Result<()> {
    let mut stage = Stage::new("debug_lines")?;
    stage.load(&SceneDesc {
        materials: vec![colored([0.4; 3], 0.9)],
        meshes: vec![floor(0, 60.0)],
        instances: vec![ground()],
        ..SceneDesc::default()
    })?;
    let mut empty = run(&mut stage, |_| {})?;
    let before = stage.picture("without")?;
    let reserved = stage.gpu.reserved_memory();
    let mut few = run(&mut stage, shapes)?;
    shapes(stage.renderer.lines());
    let shown = stage.picture("shapes")?;
    let mut crowd = run(&mut stage, many)?;
    stage.rewind();
    let mut again = run(&mut stage, |_| {})?;
    let after = stage.picture("again")?;
    for (name, timing) in [
        ("no lines yet", &mut empty),
        ("a few shapes", &mut few),
        ("20000 lines", &mut crowd),
        ("no lines again", &mut again),
    ] {
        println!("{name}");
        timing.report(&["lines"]);
    }
    println!(
        "memory of the lines {} KB",
        (stage.gpu.reserved_memory() - reserved) >> 10
    );
    let everywhere = vec![true; before.len() / 4];
    let area = changed(&before, &shown, 24).iter().filter(|spot| **spot).count();
    let left = difference(&before, &after, &everywhere);
    println!("pixels with lines {area}, difference after them {left:.3}");
    let unused = [&empty, &again]
        .iter()
        .all(|timing| timing.passes.iter().all(|(name, _)| *name != "lines"));
    if !unused || !(3_000..80_000).contains(&area) || left > 0.5 {
        return Err(Error::new("lines.picture", "lines are missing or stay behind"));
    }
    stage.finish()
}
