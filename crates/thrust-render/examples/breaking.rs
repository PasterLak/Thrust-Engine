mod support;

use std::time::Instant;
use support::{Stage, ball, colored, floor, place, single};
use thrust_asset::{Mesh, Shard, seeds, shatter};
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_physics::{BodyDesc, BreakDesc, Piece, RigidBodies, Seam, Shape, Surroundings};
use thrust_render::{Instance, Motion, SceneDesc, SceneMesh, Visibility};

const DELTA: f32 = 1.0 / 60.0;
const FRAMES: u32 = 300;
const SHOWN: [u32; 8] = [20, 34, 38, 48, 75, 110, 150, 299];
const BALL: f32 = 0.16;

struct Thing {
    half: Vec3,
    place: Vec3,
    count: usize,
    focus: Option<(Vec3, f32)>,
    materials: [usize; 2],
    density: f32,
    toughness: f32,
    reach: f32,
    holds: fn(Vec3, Vec3) -> bool,
}

const THINGS: [Thing; 3] = [
    Thing {
        half: vec3(1.4, 1.1, 0.12),
        place: vec3(-1.9, 1.1, 0.0),
        count: 90,
        focus: Some((vec3(0.1, 0.1, 0.0), 0.7)),
        materials: [1, 2],
        density: 1800.0,
        toughness: 900.0,
        reach: 0.6,
        holds: |center, half| center.y < 0.2 - half.y,
    },
    Thing {
        half: vec3(0.9, 0.9, 0.02),
        place: vec3(1.3, 1.1, 0.0),
        count: 110,
        focus: Some((Vec3::ZERO, 0.9)),
        materials: [3, 3],
        density: 2500.0,
        toughness: 1500.0,
        reach: 0.8,
        holds: |center, half| (half - center.abs()).min_element().min(0.1) < 0.02 && center.y < 0.1 - half.y,
    },
    Thing {
        half: vec3(0.35, 0.35, 0.35),
        place: vec3(3.0, 2.6, 0.2),
        count: 24,
        focus: None,
        materials: [4, 5],
        density: 500.0,
        toughness: 700.0,
        reach: 0.8,
        holds: |_, _| false,
    },
];

fn block(half: Vec3) -> Mesh {
    let mut mesh = Mesh::default();
    for axis in 0..3 {
        for side in [-1.0, 1.0] {
            let mut normal = Vec3::ZERO;
            normal[axis] = side;
            let across = vec3(normal.y, normal.z, normal.x);
            let along = normal.cross(across);
            let corner = |a: f32, b: f32| ((normal + across * a + along * b) * half).to_array();
            let corners = [
                corner(-1.0, -1.0),
                corner(1.0, -1.0),
                corner(1.0, 1.0),
                corner(-1.0, 1.0),
            ];
            mesh.quad(corners, [[0.0; 2]; 4], normal.to_array());
        }
    }
    mesh
}

fn guided(mesh: usize, position: Vec3) -> Instance {
    Instance {
        mesh,
        transform: Affine3A::from_translation(position),
        visibility: Visibility::Solid,
        motion: Motion::Guided,
    }
}

fn add(bodies: &mut RigidBodies, thing: &Thing, shards: &[Shard]) -> Result<usize> {
    let piece = |shard: &Shard| {
        let piece = Piece::new(&shard.corners, shard.center, shard.volume * thing.density)?;
        Some(Piece {
            anchored: (thing.holds)(shard.center, thing.half),
            ..piece
        })
    };
    let pieces: Option<Vec<_>> = shards.iter().map(piece).collect();
    let pieces = pieces.ok_or_else(|| Error::new("breaking.shard", "a shard has no volume"))?;
    let mut seams = Vec::new();
    for (index, shard) in shards.iter().enumerate() {
        let others = shard.bonds.iter().filter(|bond| bond.shard > index);
        seams.extend(others.map(|bond| Seam {
            pieces: [index, bond.shard],
            middle: bond.middle,
            strength: bond.area * thing.toughness,
        }));
    }
    let desc = BreakDesc {
        rotation: Quat::IDENTITY,
        position: thing.place,
        friction: 0.7,
        bounce: 0.1,
        drag: 0.2,
        buoyancy: 1.0,
        reach: thing.reach,
    };
    Ok(bodies.add_breakable(&pieces, &seams, &desc))
}

fn main() -> Result<()> {
    let mut stage = Stage::new("breaking")?;
    (stage.eye, stage.target) = (vec3(1.4, 2.0, 6.4), vec3(0.3, 1.0, 0.0));
    let materials = vec![
        colored([0.35, 0.36, 0.37], 0.8),
        colored([0.55, 0.16, 0.09], 0.85),
        colored([0.42, 0.34, 0.29], 0.95),
        colored([0.25, 0.55, 0.5], 0.08),
        colored([0.5, 0.3, 0.12], 0.6),
        colored([0.7, 0.5, 0.27], 0.8),
        colored([0.05; 3], 0.35),
    ];
    let mut meshes = vec![floor(0, 40.0), single(6, ball(24, 0.0))];
    let mut instances = vec![place(0, Vec3::ZERO)];
    instances.extend([guided(1, Vec3::ZERO), guided(1, Vec3::ZERO)]);
    let mut bodies = RigidBodies::new(0.2, 1.7);
    bodies.surround(Surroundings {
        water: None,
        fastest: 40.0,
    });
    bodies.add_wall(vec3(0.0, -0.5, 0.0), vec3(40.0, 0.5, 40.0), 0.0);
    let start = Instant::now();
    let mut things = Vec::new();
    for (index, thing) in THINGS.iter().enumerate() {
        let whole = block(thing.half);
        let seeds = seeds(&whole, thing.count, thing.focus, index as u64 + 5);
        let shards = shatter(&whole, &seeds);
        things.push((add(&mut bodies, thing, &shards)?, instances.len()));
        for shard in shards {
            instances.push(guided(meshes.len(), thing.place + shard.center));
            let parts = [
                (thing.materials[0], shard.outside),
                (thing.materials[1], shard.inside),
            ];
            meshes.push(SceneMesh {
                parts: parts
                    .into_iter()
                    .filter(|(_, mesh)| !mesh.indices.is_empty())
                    .collect(),
                flexible: false,
            });
        }
    }
    println!(
        "{} shards made in {:.1} ms",
        meshes.len() - 2,
        start.elapsed().as_secs_f32() * 1000.0
    );
    let round = Shape::ball(Vec3::ZERO, BALL);
    let balls = [vec3(-1.6, 1.3, 7.0), vec3(1.4, 1.2, 7.0)].map(|position| {
        let desc = BodyDesc {
            rotation: Quat::IDENTITY,
            position,
            mass: 40.0,
            friction: 0.5,
            bounce: 0.1,
            drag: 0.1,
            buoyancy: 1.0,
        };
        (bodies.add(&round, desc), position)
    });
    let whole: Vec<_> = things.iter().map(|(id, _)| bodies.seams(*id)).collect();
    stage.load(&SceneDesc {
        materials,
        meshes,
        instances,
        ..SceneDesc::default()
    })?;
    let (mut most, mut sum) = (0.0_f32, 0.0);
    for frame in 0..FRAMES {
        if frame == 5 {
            let falling = bodies.piece_body(things[2].0, 0);
            bodies.release(falling, Vec3::ZERO, vec3(0.8, 0.0, 1.1));
            for (ball, _) in balls {
                bodies.release(ball, vec3(0.0, 1.5, -17.0), Vec3::ZERO);
            }
        }
        let start = Instant::now();
        bodies.advance(DELTA, None, |_, _| {});
        let spent = start.elapsed().as_secs_f32() * 1000.0;
        (most, sum) = (most.max(spent), sum + spent);
        for (index, (ball, _)) in balls.iter().enumerate() {
            let place = bodies.shown(*ball) * Affine3A::from_scale(Vec3::splat(BALL));
            stage.renderer.guide(index + 1, Some(place));
        }
        for (id, first) in &things {
            let renderer = &mut stage.renderer;
            bodies.pieces(*id, |piece, place| renderer.guide(first + piece, Some(place)));
        }
        if SHOWN.contains(&frame) {
            stage.picture(&format!("{frame:03}"))?;
        } else {
            stage.draw(None)?;
        }
    }
    let left: Vec<_> = things.iter().map(|(id, _)| bodies.seams(*id)).collect();
    println!("seams {whole:?}, left {left:?}");
    println!(
        "physics {:.2} ms a frame, longest {most:.2} ms",
        sum / FRAMES as f32
    );
    if left.iter().zip(&whole).any(|(left, whole)| left >= whole) {
        return Err(Error::new("breaking.whole", "a thing did not break"));
    }
    stage.finish()
}
