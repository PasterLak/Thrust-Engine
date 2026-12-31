mod support;
#[path = "../../thrust-gl/examples/support/worlds.rs"]
mod worlds;

use std::sync::Arc;
use std::time::Instant;
use support::{Stage, Timing, colored, cube, difference};
use thrust_core::math::{Affine3A, DVec3, Vec3, vec3};
use thrust_core::world::Origin;
use thrust_core::{Error, Result};
use thrust_render::{
    Environment, Globe, Ground, Instance, InstanceId, MeshId, Motion, Relief, Rough, SceneDesc, Space,
    Visibility,
};
use worlds::{RADIUS, STOPS, World, space, worlds};

const FLIGHT: u32 = 600;
const SETTLE: u32 = 48;
const MOST_JUMP: f32 = 6.0;
const MOST_SHIFT: f32 = 0.2;
const HEADING: Vec3 = vec3(0.62, 0.0, -0.78);

fn fly(stage: &mut Stage, world: &World, height: f64, pitch: f32) -> Result<()> {
    let above = height * RADIUS.min(world.globe.radius) / RADIUS;
    let eye = world.globe.place + DVec3::Y * (world.globe.radius + world.top + above);
    let origin = Origin::near(eye);
    if origin != stage.renderer.origin() {
        stage.renderer.set_origin(origin);
    }
    stage
        .renderer
        .set_space(&mut stage.gpu, Some(&space(world, above)))?;
    stage.eye = origin.local(eye);
    stage.target = stage.eye + HEADING * pitch.cos() + Vec3::Y * pitch.sin();
    let spot = stage.eye + HEADING * 9.0 + vec3(3.0, 0.0, 2.4);
    let way = origin.place(spot) - world.globe.place;
    let down = world.globe.turn.as_dquat().normalize().inverse() * way.normalize();
    let ground = world.globe.radius + world.relief.height(down, 0.6);
    let spot = spot + Vec3::Y * ((ground - way.length()) as f32 + 0.45);
    let thing = (height < 5.0).then(|| Affine3A::from_translation(spot));
    stage.renderer.guide(InstanceId(0), thing);
    Ok(())
}

fn shift(stage: &mut Stage, label: &str) -> Result<()> {
    (0..SETTLE).try_for_each(|_| stage.draw(None))?;
    let mut pictures = vec![stage.picture("flight")?];
    for moves in [false, true] {
        if moves {
            let away = stage.eye + vec3(3000.0, 0.0, -5000.0);
            if let Some(shift) = stage.renderer.origin().follow(away) {
                stage.renderer.shift(shift);
                stage.eye -= shift.meters();
                stage.target -= shift.meters();
            }
        }
        stage.draw(None)?;
        pictures.push(stage.picture("flight")?);
    }
    let all = vec![true; pictures[0].len() / 4];
    let [calm, moved] = [0, 1].map(|step| difference(&pictures[step], &pictures[step + 1], &all));
    println!("{label}: two frames differ by {calm:.3} of 255, with a shift between them by {moved:.3}");
    if moved > calm + MOST_SHIFT {
        return Err(Error::new(
            "landing.shift",
            "the ground jumps with a moving origin",
        ));
    }
    Ok(())
}

fn main() -> Result<()> {
    let patches = std::env::args().find_map(|text| text.strip_prefix("--patches=")?.parse().ok());
    let patches: usize = patches.unwrap_or(1024);
    let asked = |name: &str| std::env::args().any(|argument| argument == name);
    let mut stage = Stage::new("landing")?;
    let before = stage.gpu.reserved_memory();
    stage.load(&SceneDesc {
        materials: vec![colored([0.8, 0.3, 0.1], 0.4)],
        meshes: vec![cube(0)],
        instances: vec![Instance {
            mesh: MeshId(0),
            transform: Affine3A::IDENTITY,
            visibility: Visibility::Solid,
            motion: Motion::Guided,
        }],
        ground_patches: patches,
        ..SceneDesc::default()
    })?;
    let taken = stage.gpu.reserved_memory() - before;
    println!("the scene with {patches} patches takes {} MB", taken >> 20);
    if asked("--memory") {
        return stage.finish();
    }
    stage.environment = Environment {
        cloud_cover: 0.35,
        ..Environment::default()
    };
    for (label, world) in ["earth", "moon"].into_iter().zip(&worlds()) {
        stage
            .renderer
            .set_space(&mut stage.gpu, Some(&space(world, 0.0)))?;
        let ground = Ground {
            patches,
            ..Ground::new(1, Arc::new(world.relief))
        };
        stage.renderer.set_ground(Some(&ground))?;
        for stop in &STOPS {
            fly(&mut stage, world, stop.height, stop.pitch)?;
            let start = Instant::now();
            stage.renderer.finish_ground(&mut stage.gpu, stage.eye)?;
            let waited = start.elapsed().as_secs_f32() * 1000.0;
            stage.rewind();
            (0..SETTLE).try_for_each(|_| stage.draw(None))?;
            stage.picture(&format!("{label}-{}", stop.name))?;
            if asked("--measure") {
                println!("{label} {}: all patches after {waited:.0} ms", stop.name);
                let mut timing = Timing::default();
                (0..120).try_for_each(|_| stage.draw(Some(&mut timing)))?;
                timing.report(&["soil", "soil_build", "soil_refit", "tlas", "gbuffer", "lighting"]);
            }
        }
        if asked("--measure") {
            let mut timing = Timing::default();
            let mut late = 0;
            for frame in 0..FLIGHT {
                let part = f64::from(frame) / f64::from(FLIGHT - 1);
                fly(&mut stage, world, 4.0e5 * (1.8 / 4.0e5_f64).powf(part), -0.3)?;
                stage.draw(Some(&mut timing))?;
                late += u32::from(stage.renderer.is_ground_behind());
            }
            println!("{label} landing: {late} of {FLIGHT} frames waited for patches");
            timing.report(&["soil", "soil_build", "soil_refit", "tlas", "gbuffer", "lighting"]);
            continue;
        }
        let mut last: Option<Vec<u8>> = None;
        let mut worst = 0.0_f32;
        for frame in 0..60 {
            fly(&mut stage, world, 3000.0 * 0.995_f64.powi(frame), -0.2)?;
            stage.renderer.finish_ground(&mut stage.gpu, stage.eye)?;
            stage.draw(None)?;
            let pixels = stage.picture("flight")?;
            if let Some(last) = last.as_ref().filter(|_| frame > 30) {
                worst = worst.max(difference(last, &pixels, &vec![true; pixels.len() / 4]));
            }
            last = Some(pixels);
        }
        println!("{label}: largest change between two frames {worst:.2} of 255");
        if worst > MOST_JUMP {
            return Err(Error::new("landing.jump", "the ground jumps while landing"));
        }
        shift(&mut stage, label)?;
    }
    stage.finish()
}
