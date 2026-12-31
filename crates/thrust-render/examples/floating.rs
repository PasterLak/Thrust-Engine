mod support;

use support::{Stage, Timing, colored, cube, floor, place, single};
use thrust_asset::Mesh;
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_render::{
    Burst, Impact, Material, MeshId, ParticleExtras, ParticleKind, ParticleRoom, ParticleShape, Renderer,
    SceneDesc,
};

const FLAME: usize = 0;
const CHIP: usize = 1;
const ROCKET: usize = 2;
const SMOKE: usize = 3;
const BRICK: usize = 4;
const BRICK_MESH: usize = 3;
const CAPACITY: usize = 60_000;
const LIMITS: [(&str, f32); 3] = [("fire", 4.0), ("shade", 3.0), ("bricks", 4.0)];

fn kinds() -> Vec<ParticleKind> {
    vec![
        ParticleKind {
            color: [vec3(1.0, 0.55, 0.18), vec3(1.0, 0.16, 0.02)],
            size: [0.34, 0.08],
            glow: 9.0,
            opacity: 0.0,
            gravity: -0.12,
            drag: 1.0,
            fade: 0.7,
            ..ParticleKind::default()
        },
        ParticleKind {
            shape: ParticleShape::Chip,
            color: [vec3(0.35, 0.22, 0.12); 2],
            size: [0.16; 2],
            impact: Impact::Bounce(0.3),
            spin: 8.0,
            fade: 0.05,
            ..ParticleKind::default()
        },
        ParticleKind {
            color: [vec3(0.5, 0.75, 1.0), vec3(0.25, 0.35, 1.0)],
            size: [0.12, 0.1],
            glow: 60.0,
            opacity: 0.0,
            gravity: 0.4,
            drag: 0.1,
            trail: 0.7,
            ..ParticleKind::default()
        },
        ParticleKind {
            color: [vec3(0.55, 0.53, 0.5); 2],
            size: [0.6, 1.3],
            opacity: 0.35,
            gravity: -0.03,
            drag: 1.2,
            fade: 0.6,
            ..ParticleKind::default()
        },
        ParticleKind {
            size: [0.3; 2],
            impact: Impact::Bounce(0.4),
            spin: 9.0,
            fade: 0.05,
            trail: 0.0,
            model: Some(MeshId(BRICK_MESH)),
            ..ParticleKind::default()
        },
    ]
}

fn scene(extras: ParticleExtras) -> SceneDesc {
    let mirror = Material {
        metal: 1.0,
        ..colored([0.92; 3], 0.02)
    };
    let mut wall = place(1, vec3(-2.2, 1.3, -2.6));
    wall.transform = Affine3A::from_rotation_translation(Quat::from_rotation_y(0.45), vec3(-2.2, 1.3, -2.6));
    SceneDesc {
        materials: vec![
            colored([0.45, 0.43, 0.4], 0.85),
            mirror,
            colored([0.6, 0.25, 0.18], 0.7),
            colored([0.55, 0.2, 0.12], 0.8),
        ],
        meshes: vec![
            floor(0, 40.0),
            single(1, Mesh::cuboid(vec3(1.5, 1.3, 0.05))),
            cube(2),
            single(3, Mesh::cuboid(vec3(0.5, 0.25, 0.25))),
        ],
        instances: vec![place(0, Vec3::ZERO), wall, place(2, vec3(2.4, 0.5, -1.4))],
        particles: ParticleRoom {
            kinds: kinds(),
            capacity: CAPACITY,
        },
        particle_extras: extras,
        ..SceneDesc::default()
    }
}

fn all() -> ParticleExtras {
    ParticleExtras {
        traced: true,
        lamps: 16,
        trails: 256,
        models: 512,
    }
}

fn play(renderer: &mut Renderer, act: &str, frame: u32) -> Result<()> {
    match act {
        "fire" => renderer.burst(&Burst {
            kind: FLAME,
            count: 5,
            position: vec3(0.3, 0.25, 0.0),
            radius: 0.22,
            spread: 0.5,
            speed: [0.4, 1.4],
            life: [0.6, 1.1],
            ..Burst::default()
        }),
        "shade" if frame.is_multiple_of(4) => {
            renderer.burst(&Burst {
                kind: CHIP,
                count: 3,
                position: vec3(-0.6, 1.8, 0.2),
                spread: 0.8,
                speed: [1.0, 3.0],
                life: [2.0; 2],
                ..Burst::default()
            })?;
            renderer.burst(&Burst {
                kind: SMOKE,
                count: 2,
                position: vec3(1.4, 0.6, 0.3),
                radius: 0.3,
                spread: 0.6,
                speed: [0.3, 1.0],
                life: [2.0, 3.0],
                ..Burst::default()
            })
        }
        "bricks" if frame.is_multiple_of(30) => renderer.burst(&Burst {
            kind: BRICK,
            count: 40,
            position: vec3(0.2, 1.2, -0.3),
            radius: 0.4,
            spread: 1.2,
            speed: [1.0, 4.5],
            life: [4.0; 2],
            ..Burst::default()
        }),
        "rockets" if frame.is_multiple_of(8) => renderer.burst(&Burst {
            kind: ROCKET,
            count: 3,
            position: vec3(0.8, 0.3, 0.2),
            spread: 0.7,
            speed: [3.0, 5.0],
            life: [1.6; 2],
            ..Burst::default()
        }),
        _ => Ok(()),
    }
}

fn act(stage: &mut Stage, name: &str, limit: f32) -> Result<()> {
    stage.environment.hour = if matches!(name, "fire" | "rockets") {
        0.0
    } else {
        10.0
    };
    for (extras, title) in [(ParticleExtras::default(), "without"), (all(), "with")] {
        let extras = ParticleExtras {
            models: all().models,
            ..extras
        };
        stage.load(&scene(extras))?;
        for frame in 0..150 {
            play(&mut stage.renderer, name, frame)?;
            stage.draw(None)?;
        }
        stage.speed = 0.0;
        let real = {
            for _ in 0..40 {
                stage.draw(None)?;
            }
            stage.picture(&format!("{name}-{title}"))?
        };
        if title == "with" {
            stage.renderer.trace_paths(true);
            for _ in 0..300 {
                stage.draw(None)?;
            }
            let exact = stage.picture(&format!("{name}-paths"))?;
            stage.renderer.trace_paths(false);
            let apart = support::difference(&real, &exact, &vec![true; real.len() / 4]);
            println!("{name}: mean difference to the path tracer {apart:.2}");
            if apart > limit {
                return Err(Error::new(
                    "floating.paths",
                    "particles differ from the path tracer",
                ));
            }
        }
        stage.speed = 1.0;
    }
    Ok(())
}

fn trails(stage: &mut Stage) -> Result<()> {
    stage.environment.hour = 0.0;
    let mut seen = Vec::new();
    for trails in [0, 256] {
        stage.load(&scene(ParticleExtras { trails, ..all() }))?;
        for frame in 0..150 {
            play(&mut stage.renderer, "rockets", frame)?;
            stage.draw(None)?;
        }
        seen.push(stage.picture(&format!("rockets-{trails}"))?);
    }
    let changed = support::changed(&seen[0], &seen[1], 24);
    let share = changed.iter().filter(|changed| **changed).count() as f32 / changed.len() as f32;
    println!("rockets: trails change {:.1} % of the picture", share * 100.0);
    if share < 0.02 {
        return Err(Error::new("floating.trails", "trails are missing"));
    }
    Ok(())
}

fn cost(stage: &mut Stage) -> Result<()> {
    stage.environment.hour = 10.0;
    let only = |traced, lamps, trails, models| ParticleExtras {
        traced,
        lamps,
        trails,
        models,
    };
    let cases = [
        ("plain chips", CHIP, only(false, 0, 0, 0)),
        ("chips seen by rays", CHIP, only(true, 0, 0, 0)),
        ("plain flames", FLAME, only(false, 0, 0, 0)),
        ("flames that light", FLAME, only(false, 16, 0, 0)),
        ("trails", ROCKET, only(false, 0, 10_000, 0)),
        ("bricks", BRICK, only(false, 0, 0, 10_000)),
    ];
    for (name, kind, extras) in cases {
        stage.load(&scene(extras))?;
        let many = matches!(kind, CHIP | FLAME);
        let mut busy = Timing::default();
        for frame in 0..200 {
            for corner in 0..8u32 {
                stage.renderer.burst(&Burst {
                    kind,
                    count: if many { 60 } else { 10 },
                    position: vec3(corner as f32 * 1.2 - 4.2, 0.6, -1.0),
                    spread: 0.8,
                    speed: [1.0, 5.0],
                    life: [2.0; 2],
                    ..Burst::default()
                })?;
            }
            stage.draw((frame >= 130).then_some(&mut busy))?;
        }
        println!("{} {name}", if many { 57_600 } else { 9_600 });
        busy.report(&[
            "particle_gather",
            "particle_lamps",
            "particle_boxes",
            "particle_step",
            "particle_draw",
            "particle_trails",
            "animate",
            "tlas",
            "gbuffer",
            "lighting",
            "compose",
        ]);
    }
    Ok(())
}

fn main() -> Result<()> {
    let mut stage = Stage::new("floating")?;
    stage.eye = vec3(0.4, 1.7, 5.2);
    stage.target = vec3(0.0, 0.9, 0.0);
    if std::env::args().any(|word| word == "--cost") {
        cost(&mut stage)?;
        return stage.finish();
    }
    let words: Vec<String> = std::env::args().collect();
    let chosen = |name: &str| words.iter().any(|word| word == name);
    let every = !chosen("rockets") && !LIMITS.iter().any(|(name, _)| chosen(name));
    if every || chosen("rockets") {
        trails(&mut stage)?;
    }
    for (name, limit) in LIMITS {
        if !every && !chosen(name) {
            continue;
        }
        act(&mut stage, name, limit)?;
    }
    stage.finish()
}
