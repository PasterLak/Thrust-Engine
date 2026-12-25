mod support;

use std::sync::Arc;
use std::time::Instant;
use support::scene::{ball, placed};
use support::{SIZE, Stage, Timing, asked, cache, difference};
use thrust_core::math::{Affine3A, DVec3, Quat, Vec3, dvec3, vec3};
use thrust_core::world::{Origin, Place};
use thrust_core::{Error, Result};
use thrust_gl::{
    Environment, Globe, Ground, Material, Motion, OpenGl, Quality, Relief, Rough, SceneDesc, SceneMesh, Space,
};
use thrust_platform::{GlConfig, GlContext, GlFlavor};

const RADIUS: f64 = 6.371e6;
const MOON: f64 = 1.7374e6;
const AU: f64 = 1.495_978_707e11;
const FLIGHT: u32 = 900;
const MOST_JUMP: f32 = 6.0;

struct Stop {
    name: &'static str,
    height: f64,
    pitch: f32,
}

const STOPS: [Stop; 6] = [
    Stop {
        name: "orbit",
        height: 4.0e5,
        pitch: -0.42,
    },
    Stop {
        name: "high",
        height: 6.0e4,
        pitch: -0.3,
    },
    Stop {
        name: "clouds",
        height: 9000.0,
        pitch: -0.22,
    },
    Stop {
        name: "valley",
        height: 1500.0,
        pitch: -0.12,
    },
    Stop {
        name: "low",
        height: 150.0,
        pitch: -0.05,
    },
    Stop {
        name: "ground",
        height: 1.8,
        pitch: 0.03,
    },
];

struct World {
    globe: Globe,
    relief: Rough,
    top: f64,
}

fn landing_place(relief: &Rough) -> DVec3 {
    let mut best = (f64::MIN, DVec3::Y);
    for index in 0..4000 {
        let y = 0.75 - f64::from(index) / 4000.0 * 1.5;
        let angle = f64::from(index) * 2.399_963;
        let flat = (1.0 - y * y).sqrt();
        let direction = dvec3(angle.cos() * flat, y, angle.sin() * flat);
        let here = relief.height(direction, 500.0);
        if relief.sea && here < 5.0 {
            continue;
        }
        let side = direction.any_orthonormal_vector();
        let other = direction.cross(side);
        let ring = (0..12).map(|step| {
            let turn = f64::from(step) * std::f64::consts::FRAC_PI_6;
            let spot = direction + (side * turn.cos() + other * turn.sin()) * (9_000.0 / relief.radius);
            relief.height(spot.normalize(), 500.0)
        });
        let highest = ring.fold(0.0, f64::max);
        let score = highest - here * 1.3;
        if score > best.0 {
            best = (score, direction);
        }
    }
    best.1
}

fn world(relief: Rough, globe: Globe) -> World {
    let direction = landing_place(&relief);
    let turn = Quat::from_rotation_arc(direction.as_vec3(), Vec3::Y);
    let up = turn.as_dquat().normalize().inverse() * DVec3::Y;
    World {
        globe: Globe { turn, ..globe },
        top: relief.height(up, 1.0),
        relief,
    }
}

fn space(world: &World, height: f64) -> Space {
    let sun = Globe {
        place: Place::meters(dvec3(-0.72, 0.42, -0.55).normalize() * AU),
        radius: 6.957e8,
        glow: vec3(1.0, 0.86, 0.62) * 60.0,
        ..Globe::default()
    };
    Space {
        globes: vec![sun, world.globe],
        star: 0,
        air: if world.globe.air_depth > 0.0 {
            (-(height / 16_000.0).powi(2)).exp() as f32
        } else {
            0.0
        },
    }
}

fn fly(stage: &mut Stage<OpenGl>, world: &World, height: f64, pitch: f32) -> Result<()> {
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
    stage
        .renderer
        .guide(0, (height < 5.0).then_some(Affine3A::from_translation(ball)));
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
    let mut stage = Stage::<OpenGl>::new(cache("gl-landing")?, context, Quality::desktop())?;
    let paint = Material {
        color: [0.8, 0.3, 0.1],
        roughness: 0.4,
        ..Material::default()
    };
    stage.load(&SceneDesc {
        materials: vec![paint],
        meshes: vec![SceneMesh {
            parts: vec![(0, ball(24))],
            flexible: false,
        }],
        instances: vec![placed(0, Vec3::ZERO, 0.0, 1.0, Motion::Guided)],
        ..SceneDesc::default()
    })?;
    stage.environment = Environment {
        cloud_cover: 0.35,
        ..Environment::default()
    };
    let earth = world(
        Rough::earth(RADIUS, 11),
        Globe {
            place: Place::meters(DVec3::X * 1.0e9),
            radius: RADIUS,
            clouds: 0.5,
            air: vec3(0.24, 0.45, 1.0),
            air_depth: 1.2e4,
            ..Globe::default()
        },
    );
    let moon = world(
        Rough::moon(MOON, 4),
        Globe {
            place: Place::meters(DVec3::Z * 4.0e8),
            radius: MOON,
            ..Globe::default()
        },
    );
    for (label, world) in [("earth", &earth), ("moon", &moon)] {
        println!("{label}: landing at {:.0} m", world.top);
        stage.renderer.set_space(Some(&space(world, 0.0)))?;
        stage
            .renderer
            .set_ground(Some(&Ground::new(1, Arc::new(world.relief))))?;
        for stop in &STOPS {
            fly(&mut stage, world, stop.height, stop.pitch)?;
            let start = Instant::now();
            stage.renderer.finish_ground(stage.eye)?;
            let waited = start.elapsed().as_secs_f32() * 1000.0;
            stage.frame = 0;
            for _ in 0..4 {
                stage.draw(None)?;
            }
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
                fly(&mut stage, world, 4.0e5 * (1.8 / 4.0e5_f64).powf(part), -0.3)?;
                stage.draw(Some(&mut timing))?;
                late += u32::from(stage.renderer.is_ground_behind());
            }
            timing.report("landing");
            println!("  {late} of {FLIGHT} frames waited for patches");
        } else {
            let mut last: Option<Vec<u8>> = None;
            let mut worst = 0.0_f32;
            for frame in 0..60 {
                fly(&mut stage, world, 3000.0 * 0.995_f64.powi(frame), -0.2)?;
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
    stage.finish()
}
