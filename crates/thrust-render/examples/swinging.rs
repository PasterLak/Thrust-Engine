mod support;

use std::time::Instant;
use support::{Stage, Timing, ball, colored, difference, floor, place, single};
use thrust_animation::{Capsule, Hair, HairDesc};
use thrust_asset::{Fur, Influence, Locks, Mesh};
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_render::{
    Instance, InstanceId, Lamp, Material, MaterialId, MeshId, Motion, SceneDesc, SceneMesh, Skin, SkinPart,
};

const RADIUS: f32 = 0.1;
const NECK: f32 = 0.045;
const LOCKS: usize = 96;
const POINTS: usize = 9;
const SAMPLES: usize = 192;
const LIMIT: f32 = 9.0;
const DELTA: f32 = 1.0 / 60.0;
const MIDDLE: Vec3 = vec3(0.0, 0.42, 0.0);

fn scaled(mut mesh: Mesh, size: f32) -> Mesh {
    for vertex in &mut mesh.vertices {
        vertex.position = vertex.position.map(|part| part * size);
    }
    mesh
}

fn fur() -> Fur {
    Fur {
        density: 260_000.0,
        length: [0.15, 0.2],
        thickness: 0.0006,
        joints: 9,
        comb: [0.0, -1.1, 0.0],
        clump: 0.12,
        ..Fur::default()
    }
}

fn scene(hair: Mesh, influences: Vec<Influence>, bones: usize) -> SceneDesc {
    let brown = Material {
        hair: true,
        ..colored([0.3, 0.16, 0.07], 0.3)
    };
    let guided = |mesh: usize| Instance {
        motion: Motion::Guided,
        ..place(mesh, MIDDLE)
    };
    let lamp = |position: Vec3, color: Vec3| Lamp {
        position,
        color,
        radius: 6.0,
        ..Lamp::default()
    };
    SceneDesc {
        materials: vec![
            colored([0.2; 3], 0.9),
            colored([0.62, 0.42, 0.33], 0.6),
            colored([0.12, 0.07, 0.04], 0.9),
            brown,
        ],
        meshes: vec![
            floor(0, 3.0),
            single(1, scaled(ball(48, 0.0), RADIUS)),
            single(1, scaled(ball(32, 0.0), NECK)),
            SceneMesh {
                parts: vec![(MaterialId(3), hair)],
                flexible: false,
            },
        ],
        instances: vec![
            place(0, Vec3::ZERO),
            guided(1),
            Instance {
                transform: Affine3A::from_scale_rotation_translation(
                    vec3(1.0, 4.0, 1.0),
                    Quat::IDENTITY,
                    MIDDLE - Vec3::Y * 0.17,
                ),
                ..place(2, Vec3::ZERO)
            },
            guided(3),
        ],
        lamps: vec![
            lamp(vec3(-0.9, 1.0, 0.9), vec3(1.0, 0.72, 0.45) * 2.0),
            lamp(vec3(0.9, 0.9, -0.6), vec3(0.5, 0.7, 1.0) * 3.0),
        ],
        skins: vec![Skin {
            mesh: MeshId(3),
            bones,
            morphs: 0,
            parts: vec![SkinPart {
                influences,
                ..SkinPart::default()
            }],
        }],
        ..SceneDesc::default()
    }
}

fn bodies(middle: Vec3) -> [Capsule; 2] {
    [
        Capsule {
            ends: [middle; 2],
            radius: RADIUS,
        },
        Capsule {
            ends: [middle - Vec3::Y * 0.32, middle],
            radius: NECK,
        },
    ]
}

struct Head {
    hair: Hair,
    time: f32,
    spent: f32,
    steps: u32,
}

impl Head {
    fn sway(&mut self, stage: &mut Stage, turns: f32, wind: Vec3) {
        self.time += DELTA;
        let turn = Quat::from_rotation_y((self.time * 7.0).sin() * turns);
        let head = Affine3A::from_rotation_translation(turn, MIDDLE);
        let start = Instant::now();
        self.hair.sway(&head, &bodies(MIDDLE), wind, DELTA);
        for instance in [1, 3] {
            stage.renderer.guide(InstanceId(instance), Some(head));
        }
        if !self.hair.is_still()
            && let Some(actor) = stage.renderer.actor(InstanceId(3))
        {
            self.hair.write(actor.bones);
        }
        self.spent += start.elapsed().as_secs_f32() * 1e6;
        self.steps += 1;
    }
}

fn main() -> Result<()> {
    let mut stage = Stage::new("swinging")?;
    stage.eye = vec3(0.16, 0.44, 0.72);
    stage.target = vec3(0.0, 0.35, 0.0);
    let skull = scaled(ball(48, 0.0), RADIUS);
    let mut grown = fur().grow(&skull, |place| {
        let (up, front) = (place.y / RADIUS, place.z / RADIUS);
        ((up - front.max(0.0) * 0.9 + 0.35) * 4.0).clamp(0.0, 1.0)
    });
    let triangles = grown.triangle_count();
    let start = Instant::now();
    let locks = Locks::choose(&grown, &fur(), LOCKS, POINTS)?;
    let influences = locks.bind(&grown, &fur())?;
    let (count, bones) = (locks.count(), locks.bones());
    let mut hair = Hair::new(HairDesc::default(), locks);
    hair.style(3.0, &bodies(Vec3::ZERO), &mut grown, &influences);
    let desc = scene(grown, influences, bones);
    println!(
        "{triangles} triangles, {} locks bound and styled in {:.0} ms",
        count,
        start.elapsed().as_secs_f32() * 1e3
    );
    let mut head = Head {
        hair,
        time: 0.0,
        spent: 0.0,
        steps: 0,
    };
    stage.load(&desc)?;
    for _ in 0..60 {
        head.sway(&mut stage, 0.0, Vec3::ZERO);
        stage.draw(None)?;
    }
    if !head.hair.is_still() {
        return Err(Error::new("swinging.still", "hair does not come to rest"));
    }
    let mut still = Timing::default();
    for _ in 0..40 {
        head.sway(&mut stage, 0.0, Vec3::ZERO);
        stage.draw(Some(&mut still))?;
    }
    stage.picture("still")?;
    println!("at rest");
    still.report(&[
        "skin",
        "skin_refit",
        "skin_rebuild",
        "surfaces",
        "gbuffer",
        "lighting",
        "compose",
    ]);
    (head.time, head.spent, head.steps) = (0.0, 0.0, 0);
    let mut swinging = Timing::default();
    for frame in 0..90 {
        head.sway(&mut stage, 1.2, Vec3::ZERO);
        if [40, 47, 54, 60].contains(&frame) {
            stage.picture(&format!("turn-{frame}"))?;
        } else {
            stage.draw(Some(&mut swinging))?;
        }
    }
    println!(
        "turning, {:.0} µs of CPU time a frame",
        head.spent / head.steps as f32
    );
    swinging.report(&[
        "skin",
        "skin_refit",
        "skin_rebuild",
        "surfaces",
        "gbuffer",
        "lighting",
        "compose",
    ]);
    for _ in 0..60 {
        head.sway(&mut stage, 0.0, vec3(7.0, 0.0, 1.0));
        stage.draw(None)?;
    }
    stage.picture("wind")?;
    head.hair.reset();
    stage.environment.hour = 0.0;
    for _ in 0..240 {
        head.sway(&mut stage, 0.0, Vec3::ZERO);
        stage.draw(None)?;
    }
    let quick = stage.picture("lamps")?;
    stage.renderer.trace_paths(true);
    for _ in 0..SAMPLES {
        stage.draw(None)?;
    }
    let exact = stage.picture("lamps-paths")?;
    let far = difference(&quick, &exact, &vec![true; quick.len() / 4]);
    println!("mean difference to the path tracer under lamps {far:.2}");
    stage.finish()?;
    if far > LIMIT {
        return Err(Error::new(
            "swinging.difference",
            "hair under lamps is too far off",
        ));
    }
    Ok(())
}
