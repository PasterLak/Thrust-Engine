mod support;

use support::{Stage, Timing, colored, floor};
use thrust_core::math::{Affine3A, Quat, vec3};
use thrust_core::{Error, Result};
use thrust_render::{
    Burst, Impact, Instance, MeshId, Motion, ParticleKind, ParticleRoom, ParticleShape, Renderer, SceneDesc,
    Visibility,
};

const CAPACITY: usize = 100_000;
const SPARK: usize = 0;
const CHIP: usize = 1;
const MAGIC: usize = 2;
const TRACER: usize = 3;
const DUST: usize = 4;

fn kinds() -> Vec<ParticleKind> {
    vec![
        ParticleKind {
            shape: ParticleShape::Streak,
            color: [vec3(1.0, 0.75, 0.35), vec3(1.0, 0.2, 0.03)],
            size: [0.03, 0.015],
            glow: 60.0,
            opacity: 0.0,
            impact: Impact::Bounce(0.5),
            stretch: 0.02,
            ..ParticleKind::default()
        },
        ParticleKind {
            shape: ParticleShape::Chip,
            color: [vec3(0.45, 0.3, 0.2); 2],
            size: [0.08; 2],
            impact: Impact::Bounce(0.35),
            spin: 12.0,
            fade: 0.05,
            ..ParticleKind::default()
        },
        ParticleKind {
            color: [vec3(0.3, 0.5, 1.0), vec3(0.9, 0.2, 1.0)],
            size: [0.05, 0.12],
            glow: 25.0,
            opacity: 0.0,
            gravity: -0.12,
            drag: 1.5,
            ..ParticleKind::default()
        },
        ParticleKind {
            shape: ParticleShape::Streak,
            color: [vec3(1.0, 0.9, 0.4); 2],
            size: [0.04; 2],
            glow: 150.0,
            opacity: 0.0,
            gravity: 0.0,
            drag: 0.0,
            impact: Impact::Vanish,
            stretch: 0.03,
            ..ParticleKind::default()
        },
        ParticleKind {
            color: [vec3(0.6, 0.55, 0.5); 2],
            size: [0.3, 1.2],
            opacity: 0.25,
            gravity: 0.0,
            drag: 2.0,
            wind: 1.0,
            fade: 0.8,
            ..ParticleKind::default()
        },
    ]
}

fn scene() -> SceneDesc {
    SceneDesc {
        materials: vec![colored([0.4; 3], 0.8), colored([0.5, 0.45, 0.4], 0.8)],
        meshes: vec![floor(0, 40.0), floor(1, 2.0)],
        instances: vec![
            Instance {
                mesh: MeshId(0),
                transform: Affine3A::IDENTITY,
                visibility: Visibility::Solid,
                motion: Motion::Still,
            },
            Instance {
                mesh: MeshId(1),
                transform: Affine3A::from_rotation_translation(
                    Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                    vec3(0.0, 1.0, -2.0),
                ),
                visibility: Visibility::Solid,
                motion: Motion::Still,
            },
        ],
        particles: ParticleRoom {
            kinds: kinds(),
            capacity: CAPACITY,
        },
        ..SceneDesc::default()
    }
}

fn show(renderer: &mut Renderer, frame: u32) -> Result<()> {
    renderer.burst(&Burst {
        kind: SPARK,
        count: 12,
        position: vec3(-2.6, 1.6, 0.0),
        direction: vec3(0.5, 0.6, 0.2),
        spread: 0.5,
        speed: [3.0, 7.0],
        life: [0.6, 1.6],
        ..Burst::default()
    })?;
    renderer.burst(&Burst {
        kind: MAGIC,
        count: 10,
        position: vec3(2.6, 0.6, 0.5),
        radius: 0.4,
        speed: [0.2, 0.8],
        life: [1.0, 2.0],
        ..Burst::default()
    })?;
    if frame.is_multiple_of(12) {
        renderer.burst(&Burst {
            kind: TRACER,
            position: vec3(-6.0, 2.2, 1.0),
            direction: vec3(1.0, 0.02, 0.0),
            spread: 0.01,
            speed: [60.0; 2],
            ..Burst::default()
        })?;
    }
    if frame.is_multiple_of(60) {
        let hit = Burst {
            position: vec3(0.0, 1.2, -1.9),
            direction: vec3(0.0, 0.3, 1.0),
            spread: 1.2,
            ..Burst::default()
        };
        renderer.burst(&Burst {
            kind: CHIP,
            count: 120,
            speed: [1.0, 5.0],
            life: [3.0, 4.0],
            ..hit
        })?;
        renderer.burst(&Burst {
            kind: DUST,
            count: 40,
            speed: [0.5, 2.5],
            life: [0.8, 1.6],
            ..hit
        })?;
    }
    Ok(())
}

fn share(a: &[u8], b: &[u8]) -> f32 {
    let area = support::changed(a, b, 24);
    area.iter().filter(|changed| **changed).count() as f32 / area.len() as f32
}

fn pictures(stage: &mut Stage) -> Result<()> {
    for (name, hour) in [("day", 11.0), ("night", 0.0)] {
        stage.environment.hour = hour;
        stage.load(&scene())?;
        for _ in 0..60 {
            stage.draw(None)?;
        }
        let empty = stage.picture(&format!("{name}-before"))?;
        for frame in 0..100 {
            show(&mut stage.renderer, frame)?;
            stage.draw(None)?;
        }
        let full = stage.picture(name)?;
        for _ in 0..320 {
            stage.draw(None)?;
        }
        let after = stage.picture(&format!("{name}-after"))?;
        let sky = empty.len() / 5 * 2 / 4 * 4;
        let (during, left) = (share(&empty, &full), share(&empty[sky..], &after[sky..]));
        let apart = support::difference(&empty[sky..], &after[sky..], &vec![true; (empty.len() - sky) / 4]);
        println!(
            "{name}: particles change {:.1} % of the picture, {:.2} % after they are gone, mean difference then {apart:.2}",
            during * 100.0,
            left * 100.0
        );
        if during < 0.01 || left > 0.002 || apart > 2.0 {
            return Err(Error::new(
                "particles.picture",
                "particles are missing or do not go away",
            ));
        }
    }
    Ok(())
}

fn full_pool(stage: &mut Stage) -> Result<()> {
    stage.eye = vec3(0.0, 6.0, 20.0);
    stage.load(&scene())?;
    let mut idle = Timing::default();
    for frame in 0..100 {
        stage.draw((frame >= 40).then_some(&mut idle))?;
    }
    println!("no particles");
    idle.report(&["particle_spawn", "particle_step", "particle_draw"]);
    if idle.passes.iter().any(|(name, _)| name.starts_with("particle")) {
        return Err(Error::new("particles.idle", "an empty pool costs passes"));
    }
    for kind in [SPARK, CHIP] {
        let mut busy = Timing::default();
        for frame in 0..300 {
            for corner in 0..4u32 {
                stage.renderer.burst(&Burst {
                    kind,
                    count: CAPACITY as u32 / 400,
                    position: vec3(corner as f32 * 4.0 - 6.0, 0.5, 0.0),
                    spread: 0.6,
                    speed: [4.0, 10.0],
                    life: [1.7, 1.9],
                    ..Burst::default()
                })?;
            }
            stage.draw((frame >= 140).then_some(&mut busy))?;
        }
        println!(
            "{CAPACITY} {}",
            if kind == SPARK { "sparks" } else { "lit chips" }
        );
        busy.report(&["particle_spawn", "particle_step", "particle_draw"]);
        stage.picture(if kind == SPARK {
            "pool-sparks"
        } else {
            "pool-chips"
        })?;
    }
    for _ in 0..256 {
        stage.renderer.burst(&Burst::default())?;
    }
    if stage.renderer.burst(&Burst::default()).is_ok() {
        return Err(Error::new("particles.limit", "the limit of bursts is not kept"));
    }
    stage.draw(None)
}

fn main() -> Result<()> {
    let mut stage = Stage::new("particles")?;
    stage.eye = vec3(0.0, 2.0, 6.5);
    stage.target = vec3(0.0, 1.0, 0.0);
    pictures(&mut stage)?;
    full_pool(&mut stage)?;
    stage.finish()
}
