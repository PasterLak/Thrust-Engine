use super::scene::{ball, placed};
use super::worlds::{RADIUS, STOPS, Stop, World, space, worlds};
use super::{SIZE, Stage, Timing, asked, difference};
use std::sync::Arc;
use std::time::Instant;
use thrust_core::math::{Affine3A, DVec3, Vec3, vec3};
use thrust_core::world::Origin;
use thrust_core::{Error, Result};
use thrust_raster::{
    Backend, Environment, Ground, InstanceId, Material, MaterialId, Motion, Relief, SceneDesc, SceneHost,
    SceneMesh,
};

const FLIGHT: u32 = 900;
const MOST_JUMP: f32 = 6.0;

fn fly<B: Backend>(stage: &mut Stage<B>, world: &World, height: f64, pitch: f32) -> Result<()> {
    let above = height * RADIUS.min(world.globe.radius) / RADIUS;
    let eye = world.globe.place + DVec3::Y * (world.globe.radius + world.top + above);
    let origin = Origin::near(eye);
    if origin != stage.renderer.origin() {
        stage.renderer.set_origin(origin);
    }
    stage.renderer.set_space(Some(&space(world, above)))?;
    stage.eye = origin.local(eye);
    let forward = vec3(0.62, 0.0, -0.78) * pitch.cos() + Vec3::Y * pitch.sin();
    stage.target = stage.eye + forward;
    let ball = stage.eye + vec3(0.62, 0.0, -0.78) * 9.0 + vec3(3.0, 0.0, 2.4);
    let way = origin.place(ball) - world.globe.place;
    let down = world.globe.turn.as_dquat().normalize().inverse() * way.normalize();
    let ground = world.globe.radius + world.relief.height(down, 0.6);
    let ball = ball + Vec3::Y * ((ground - way.length()) as f32 + 0.95);
    stage.renderer.guide(
        InstanceId(0),
        (height < 5.0).then_some(Affine3A::from_translation(ball)),
    );
    Ok(())
}

fn prepare<B: Backend>(stage: &mut Stage<B>) -> Result<()> {
    let paint = Material {
        color: [0.8, 0.3, 0.1],
        roughness: 0.4,
        ..Material::default()
    };
    stage.load(&SceneDesc {
        materials: vec![paint],
        meshes: vec![SceneMesh {
            parts: vec![(MaterialId(0), ball(24))],
            flexible: false,
        }],
        instances: vec![placed(0, Vec3::ZERO, 0.0, 1.0, Motion::Guided)],
        ..SceneDesc::default()
    })?;
    stage.environment = Environment {
        cloud_cover: 0.35,
        ..Environment::default()
    };
    Ok(())
}

fn stop_at<B: Backend>(stage: &mut Stage<B>, world: &World, stop: &Stop) -> Result<f32> {
    fly(stage, world, stop.height, stop.pitch)?;
    let start = Instant::now();
    stage.renderer.finish_ground(stage.eye)?;
    let waited = start.elapsed().as_secs_f32() * 1000.0;
    stage.frame = 0;
    for _ in 0..4 {
        stage.draw(None)?;
    }
    Ok(waited)
}

fn enter<B: Backend>(stage: &mut Stage<B>, world: &World) -> Result<()> {
    stage.renderer.set_space(Some(&space(world, 0.0)))?;
    stage
        .renderer
        .set_ground(Some(&Ground::new(1, Arc::new(world.relief))))
}

pub fn pictures<B: Backend>(stage: &mut Stage<B>, name: &str) -> Result<Vec<Vec<u8>>> {
    prepare(stage)?;
    let [earth, _] = worlds();
    enter(stage, &earth)?;
    let mut output = Vec::new();
    for stop in STOPS.iter().step_by(2).chain(STOPS.last()) {
        stop_at(stage, &earth, stop)?;
        output.push(stage.picture(&format!("{}-{name}", stop.name))?);
    }
    stage.renderer.set_ground(None)?;
    Ok(output)
}

pub fn run<B: Backend>(stage: &mut Stage<B>) -> Result<()> {
    prepare(stage)?;
    let [earth, moon] = worlds();
    for (label, world) in [("earth", &earth), ("moon", &moon)] {
        println!("{label}: landing at {:.0} m", world.top);
        enter(stage, world)?;
        for stop in &STOPS {
            let waited = stop_at(stage, world, stop)?;
            stage.picture(&format!("{label}-{}", stop.name))?;
            if asked("--measure") {
                println!("{label} {}: all patches after {waited:.0} ms", stop.name);
                let mut timing = Timing::default();
                (0..200).try_for_each(|_| stage.draw(Some(&mut timing)))?;
                timing.report(stop.name);
            }
        }
        if asked("--measure") {
            let mut timing = Timing::default();
            let mut late = 0;
            for frame in 0..FLIGHT {
                let part = f64::from(frame) / f64::from(FLIGHT - 1);
                fly(stage, world, 4.0e5 * (1.8 / 4.0e5_f64).powf(part), -0.3)?;
                stage.draw(Some(&mut timing))?;
                late += u32::from(stage.renderer.is_ground_behind());
            }
            timing.report("landing");
            println!("  {late} of {FLIGHT} frames waited for patches");
        } else {
            let mut last: Option<Vec<u8>> = None;
            let mut worst = 0.0_f32;
            for frame in 0..60 {
                fly(stage, world, 3000.0 * 0.995_f64.powi(frame), -0.2)?;
                stage.renderer.finish_ground(stage.eye)?;
                stage.draw(None)?;
                let pixels = stage.renderer.read_picture()?;
                if let Some(last) = &last {
                    worst = worst.max(difference(last, &pixels));
                }
                last = Some(pixels);
            }
            println!("{label}: largest change between two frames {worst:.2} of 255");
            if worst > MOST_JUMP {
                return Err(Error::new("landing.jump", "the ground jumps while landing"));
            }
        }
    }
    println!("{:?}, {SIZE:?}", stage.renderer.memory());
    Ok(())
}
