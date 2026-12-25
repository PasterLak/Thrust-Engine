mod support;

use std::time::Instant;
use support::scene::{Shot, shots, village, write_textures};
use support::{SIZE, Stage, asked, cache, difference};
use thrust_core::math::{Affine3A, I64Vec3, Quat, Vec3, vec3};
use thrust_core::world::Shift;
use thrust_core::{Error, Result};
use thrust_gl::{Burst, Decal, Impact, OpenGl, ParticleKind, Quality, SceneDesc};
use thrust_platform::{GlConfig, GlContext, GlFlavor};

const SHIFT_AT: u32 = 20;
const SOON: u32 = 21;
const LATE: u32 = 50;
const CELLS: Shift = Shift(I64Vec3::new(2, 0, -1));
const MOST_CHANGE: f32 = 0.15;

fn quality() -> Quality {
    Quality {
        lamp_shadows: 12,
        reflections: 128,
        ..Quality::desktop()
    }
}

fn scene(grass: usize, target: Vec3) -> SceneDesc {
    let mut desc = village(grass, 600);
    desc.particles.capacity = 2048;
    desc.particles.kinds = vec![ParticleKind {
        color: [vec3(1.0, 0.5, 0.2); 2],
        size: [0.05, 0.02],
        glow: 6.0,
        impact: Impact::Bounce(0.5),
        ..ParticleKind::default()
    }];
    desc.decals = vec![Decal {
        transform: Affine3A::from_scale_rotation_translation(
            vec3(2.0, 2.0, 3.0),
            Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
            target,
        ),
        material: 0,
        opacity: 0.8,
    }];
    desc
}

fn fly(stage: &mut Stage<OpenGl>, shot: &Shot, shifts: &[u32]) -> Result<[Vec<u8>; 2]> {
    stage.load(&scene(20_000, shot.target))?;
    (stage.eye, stage.target, stage.environment) = (shot.eye, shot.target, shot.environment);
    let mut fountain = shot.eye.lerp(shot.target, 0.4);
    let mut pictures = [Vec::new(), Vec::new()];
    while stage.frame <= LATE {
        if shifts.contains(&stage.frame) {
            stage.renderer.shift(CELLS);
            let way = CELLS.meters();
            stage.eye -= way;
            stage.target -= way;
            fountain -= way;
        }
        stage.renderer.burst(&Burst {
            position: fountain,
            direction: Vec3::Y,
            count: 8,
            speed: [2.0, 4.0],
            spread: 0.5,
            life: [0.8, 1.5],
            ..Burst::default()
        })?;
        let frame = stage.frame;
        let name = format!("{}-{}-{frame}", shot.name, shifts.len());
        match frame {
            SOON => pictures[0] = stage.picture(&name)?,
            LATE => pictures[1] = stage.picture(&name)?,
            _ => stage.draw(None)?,
        }
    }
    Ok(pictures)
}

fn measure(stage: &mut Stage<OpenGl>) -> Result<()> {
    let shot = &shots()[0];
    stage.load(&scene(100_000, shot.target))?;
    (stage.eye, stage.target, stage.environment) = (shot.eye, shot.target, shot.environment);
    let mut spent = [Vec::new(), Vec::new()];
    for frame in 0..400 {
        let shifts = frame > 40 && frame % 8 == 0;
        let start = Instant::now();
        if shifts {
            let back = if frame % 16 == 0 { 1 } else { -1 };
            let shift = Shift(I64Vec3::X * back);
            stage.renderer.shift(shift);
            stage.eye -= shift.meters();
            stage.target -= shift.meters();
        }
        stage.draw(None)?;
        stage.renderer.wait_idle()?;
        if frame > 40 {
            spent[usize::from(shifts)].push(start.elapsed().as_secs_f32() * 1000.0);
        }
    }
    for (times, name) in spent.iter_mut().zip(["still", "shifted"]) {
        times.sort_by(f32::total_cmp);
        println!("{name}: middle frame {:.3} ms", times[times.len() / 2]);
    }
    Ok(())
}

fn main() -> Result<()> {
    let context = GlContext::offscreen(GlConfig {
        flavor: if asked("--es") {
            GlFlavor::Embedded
        } else {
            GlFlavor::Desktop
        },
        debug: !asked("--measure"),
        vertical_sync: false,
    })?;
    let mut stage = Stage::<OpenGl>::new(cache("gl-shifting")?, context, quality())?;
    write_textures(&stage.folder)?;
    if asked("--measure") {
        return measure(&mut stage);
    }
    println!("pictures of {} x {}", SIZE[0], SIZE[1]);
    let mut worst = 0.0f32;
    for shot in shots() {
        let still = fly(&mut stage, &shot, &[])?;
        let shifted = fly(&mut stage, &shot, &[SHIFT_AT])?;
        let change = [0, 1].map(|index| difference(&still[index], &shifted[index]));
        let motion = difference(&still[0], &still[1]);
        println!(
            "{}: right after {:.3}, later {:.3}, by itself in half a second {motion:.3}",
            shot.name, change[0], change[1]
        );
        worst = worst.max(change[0]).max(change[1]);
    }
    if worst > MOST_CHANGE {
        return Err(Error::new("shifting.picture", "a shift can be seen"));
    }
    stage.finish()
}
