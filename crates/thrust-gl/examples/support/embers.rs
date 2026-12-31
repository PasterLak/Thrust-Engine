use super::scene::{block, placed};
use super::{Stage, Timing, asked, difference};
use std::sync::atomic::{AtomicUsize, Ordering};
use thrust_asset::Mesh;
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_raster::{
    Backend, Burst, Impact, Material, MaterialId, MeshId, Motion, ParticleExtras, ParticleKind, ParticleRoom,
    ParticleShape, SceneDesc, SceneHost, SceneMesh,
};

const FLAME: usize = 0;
const CHIP: usize = 1;
const ROCKET: usize = 2;
const BRICK: usize = 3;
const BRICK_MESH: usize = 3;
const PLAYED: u32 = 150;
const ACTS: [(&str, f32, ParticleExtras); 4] = [
    ("fire", 0.0, extras(false, 16, 0, 0)),
    ("chips", 10.0, extras(true, 0, 0, 0)),
    ("rockets", 0.0, extras(false, 0, 256, 0)),
    ("bricks", 10.0, extras(false, 0, 0, 512)),
];
const LEAST_CHANGE: f32 = 0.05;
const MOST_LEFT: f32 = 0.02;

const fn extras(traced: bool, lamps: usize, trails: usize, models: usize) -> ParticleExtras {
    ParticleExtras {
        traced,
        lamps,
        trails,
        models,
    }
}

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
            size: [0.6; 2],
            impact: Impact::Bounce(0.4),
            spin: 9.0,
            fade: 0.05,
            model: Some(MeshId(BRICK_MESH)),
            ..ParticleKind::default()
        },
    ]
}

fn cuboid(material: usize, half: Vec3) -> SceneMesh {
    let mut mesh = Mesh::default();
    block(&mut mesh, -half, half, 1.0);
    SceneMesh {
        parts: vec![(MaterialId(material), mesh)],
        flexible: false,
    }
}

fn scene(extras: ParticleExtras, capacity: usize) -> SceneDesc {
    let color = |color, roughness| Material {
        color,
        roughness,
        ..Material::default()
    };
    let still = |mesh, place| placed(mesh, place, 0.0, 1.0, Motion::Still);
    let mut wall = still(1, vec3(-2.2, 1.3, -2.6));
    wall.transform = Affine3A::from_rotation_translation(Quat::from_rotation_y(0.45), vec3(-2.2, 1.3, -2.6));
    SceneDesc {
        materials: vec![
            color([0.45, 0.43, 0.4], 0.85),
            Material {
                metal: 1.0,
                ..color([0.92; 3], 0.02)
            },
            color([0.6, 0.25, 0.18], 0.7),
            color([0.55, 0.2, 0.12], 0.8),
        ],
        meshes: vec![
            cuboid(0, vec3(40.0, 0.5, 40.0)),
            cuboid(1, vec3(1.5, 1.3, 0.05)),
            cuboid(2, Vec3::splat(0.5)),
            cuboid(3, vec3(0.5, 0.25, 0.25)),
        ],
        instances: vec![
            still(0, vec3(0.0, -0.5, 0.0)),
            wall,
            still(2, vec3(2.4, 0.5, -1.4)),
        ],
        particles: ParticleRoom {
            kinds: kinds(),
            capacity,
        },
        particle_extras: extras,
        ..SceneDesc::default()
    }
}

fn play<B: Backend>(stage: &mut Stage<B>, act: &str) -> Result<()> {
    let frame = stage.frame;
    let burst = match act {
        "fire" => Burst {
            kind: FLAME,
            count: 5,
            position: vec3(0.3, 0.25, 0.0),
            radius: 0.22,
            spread: 0.5,
            speed: [0.4, 1.4],
            life: [0.6, 1.1],
            ..Burst::default()
        },
        "chips" if frame.is_multiple_of(4) => Burst {
            kind: CHIP,
            count: 3,
            position: vec3(-0.6, 1.8, 0.2),
            spread: 0.8,
            speed: [1.0, 3.0],
            life: [2.0; 2],
            ..Burst::default()
        },
        "rockets" if frame.is_multiple_of(8) => Burst {
            kind: ROCKET,
            count: 3,
            position: vec3(0.8, 0.3, 0.2),
            spread: 0.7,
            speed: [3.0, 5.0],
            life: [1.6; 2],
            ..Burst::default()
        },
        "bricks" if frame.is_multiple_of(30) => Burst {
            kind: BRICK,
            count: 40,
            position: vec3(0.2, 1.2, -0.3),
            radius: 0.4,
            spread: 1.2,
            speed: [1.0, 4.5],
            life: [4.0; 2],
            ..Burst::default()
        },
        _ => return Ok(()),
    };
    stage.renderer.burst(&burst)
}

fn act<B: Backend>(stage: &mut Stage<B>, name: &str, extras: ParticleExtras) -> Result<()> {
    let mut seen = Vec::new();
    for (extras, title) in [(ParticleExtras::default(), "without"), (extras, "with")] {
        stage.load(&scene(extras, 4096))?;
        let empty = stage.picture(&format!("{name}-empty"))?;
        for _ in 0..PLAYED {
            play(stage, name)?;
            stage.draw(None)?;
        }
        let picture = stage.picture(&format!("{name}-{title}"))?;
        for _ in 0..300 {
            stage.draw(None)?;
        }
        let left = difference(&empty, &stage.picture(&format!("{name}-after"))?);
        if left > MOST_LEFT {
            let text = format!("{name}: {left:.3} is left after the last particle");
            return Err(Error::new("embers.rest", text));
        }
        seen.push(picture);
    }
    let change = difference(&seen[0], &seen[1]);
    println!("{name}: the extras change {change:.3} of 255 on average");
    if change < LEAST_CHANGE {
        return Err(Error::new("embers.picture", format!("{name} changes nothing")));
    }
    Ok(())
}

fn cost<B: Backend>(stage: &mut Stage<B>, allocations: &AtomicUsize) -> Result<()> {
    let cases = [
        ("no particles", FLAME, 0, ParticleExtras::default()),
        ("flames", FLAME, 60, ParticleExtras::default()),
        ("flames that light", FLAME, 60, extras(false, 16, 0, 0)),
        ("chips", CHIP, 60, ParticleExtras::default()),
        ("chips with shadows", CHIP, 60, extras(true, 0, 0, 0)),
        ("rockets", ROCKET, 10, ParticleExtras::default()),
        ("rockets with trails", ROCKET, 10, extras(false, 0, 10_000, 0)),
        ("bricks", BRICK, 2, extras(false, 0, 0, 2048)),
    ];
    stage.environment.hour = 10.0;
    for (name, kind, count, extras) in cases {
        stage.load(&scene(extras, 60_000))?;
        let mut timing = Timing::default();
        for times in [&mut timing.cpu, &mut timing.gpu, &mut timing.whole] {
            times.reserve(400);
        }
        let mut before = 0;
        for frame in 0..330 {
            for corner in 0..8u32 {
                stage.renderer.burst(&Burst {
                    kind,
                    count,
                    position: vec3(corner as f32 * 1.2 - 4.2, 0.6, -1.0),
                    spread: 0.8,
                    speed: [1.0, 5.0],
                    life: [2.0; 2],
                    ..Burst::default()
                })?;
            }
            if frame == 130 {
                before = allocations.load(Ordering::Relaxed);
            }
            stage.draw((frame >= 130).then_some(&mut timing))?;
        }
        let made = allocations.load(Ordering::Relaxed) - before;
        timing.report(name);
        if made > 0 {
            let text = format!("{name}: {made} heap allocations in 200 frames");
            return Err(Error::new("embers.memory", text));
        }
    }
    Ok(())
}

pub fn run<B: Backend>(stage: &mut Stage<B>, allocations: &AtomicUsize) -> Result<()> {
    (stage.eye, stage.target) = (vec3(0.4, 1.9, 5.2), vec3(0.1, 0.9, -1.0));
    if asked("--measure") {
        cost(stage, allocations)?;
        return stage.finish();
    }
    for (name, hour, extras) in ACTS {
        stage.environment.hour = hour;
        act(stage, name, extras)?;
    }
    stage.finish()
}
