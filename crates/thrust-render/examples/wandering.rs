mod support;

use std::sync::Arc;
use std::time::Instant;
use support::{Stage, Timing, ball, block, colored};
use thrust_asset::Mesh;
use thrust_core::math::{Affine3A, DVec2, DVec3, Quat, Vec3, dvec2, vec3};
use thrust_core::world::{Origin, Place};
use thrust_core::{Error, Result};
use thrust_render::{
    Instance, InstanceId, MaterialId, MeshId, Motion, Planted, Road, Roads, Rule, SceneDesc, SceneMesh,
    SceneRoom, TileDesc, TileHost, TileSpot, Tiles, Visibility, rolling, turf,
};

const LENGTH: f64 = 10_000.0;
const SPEED: f64 = 2.0;
const START: DVec3 = DVec3::new(3.0e7, 0.0, -2.0e7);
const TILES: TileDesc = TileDesc {
    side: 64,
    levels: 5,
    reach: 3.0,
    far: 2500.0,
    most: 420,
    threads: 3,
    per_frame: 2,
};
const CELLS: u32 = 32;
const MOST_INSTANCES: usize = 120_000;
const SETTLING: usize = 120;
const PICTURES: usize = 4;
const FRAME: f32 = 1000.0 / 60.0;

#[derive(Clone, Copy)]
enum Kind {
    Pine,
    FarPine,
    Bush,
    Rock,
    Post,
}

struct Growth {
    kind: [Kind; 2],
    simple_from: u8,
    levels: u8,
    rule: Rule,
}

struct Land {
    roads: Roads,
    growths: Vec<Growth>,
}

struct Tile {
    mesh: SceneMesh,
    plants: Vec<(usize, Affine3A)>,
}

struct Kept {
    mesh: usize,
    plants: Vec<(usize, Affine3A)>,
    instances: Vec<usize>,
}

struct Host<'a> {
    stage: &'a mut Stage,
    origin: Origin,
    instances: usize,
    most: usize,
}

fn hills(at: DVec2) -> f64 {
    let wide = rolling(1, at / 900.0) * 120.0 + rolling(2, at / 260.0) * 34.0;
    wide + rolling(3, at / 60.0) * 6.0 + rolling(4, at / 14.0) * 0.8
}

impl Land {
    fn new() -> Result<Self> {
        let start = dvec2(START.x, START.z);
        let bend = |step: i32| {
            let step = f64::from(step);
            start
                + dvec2(
                    step * 380.0,
                    (step * 0.9).sin() * 160.0 + (step * 0.37).cos() * 220.0,
                )
        };
        let road = |points: Vec<DVec2>, width| Road {
            points,
            width,
            shoulder: 9.0,
            smooth: 140.0,
        };
        let mut roads = Roads::default();
        roads.add(&road((-8..36).map(bend).collect(), 7.0), &hills)?;
        for step in (0..30).step_by(5) {
            let from = bend(step);
            let way = dvec2(260.0, if step % 2 == 0 { 700.0 } else { -700.0 });
            let points = vec![from, from + way * 0.4 + dvec2(90.0, 0.0), from + way];
            roads.add(&road(points, 4.5), &hills)?;
        }
        let growth = |kind, simple_from, levels, rule| Growth {
            kind,
            simple_from,
            levels,
            rule,
        };
        let growths = vec![
            growth(
                [Kind::Pine, Kind::FarPine],
                2,
                4,
                Rule {
                    seed: 11,
                    spacing: 9.0,
                    share: 0.75,
                    steepness: [0.0, 0.7],
                    from_road: [5.0, f32::MAX],
                    patch: 170.0,
                    cover: 0.45,
                    size: [0.7, 1.5],
                    ..Rule::default()
                },
            ),
            growth(
                [Kind::Bush; 2],
                9,
                1,
                Rule {
                    seed: 12,
                    spacing: 4.0,
                    share: 0.5,
                    steepness: [0.0, 0.8],
                    from_road: [1.5, f32::MAX],
                    patch: 25.0,
                    cover: 0.4,
                    size: [0.3, 1.0],
                    lean: 0.5,
                    ..Rule::default()
                },
            ),
            growth(
                [Kind::Rock; 2],
                9,
                2,
                Rule {
                    seed: 13,
                    spacing: 7.0,
                    share: 0.7,
                    steepness: [0.35, 5.0],
                    from_road: [2.0, f32::MAX],
                    size: [0.3, 1.6],
                    lean: 1.0,
                    ..Rule::default()
                },
            ),
            growth(
                [Kind::Post; 2],
                9,
                2,
                Rule {
                    seed: 14,
                    spacing: 1.2,
                    share: 0.25,
                    from_road: [0.6, 0.9],
                    ..Rule::default()
                },
            ),
        ];
        Ok(Self { roads, growths })
    }

    fn ground(&self, at: DVec2, margin: f64) -> f64 {
        self.roads.press(at, hills(at), margin)
    }

    fn tile(&self, spot: TileSpot) -> Tile {
        let corner = spot.corner(TILES.side);
        let side = spot.side(TILES.side);
        let cell = side / f64::from(CELLS);
        let skirt = cell as f32 * 1.5;
        let ground = turf(corner, side, CELLS, skirt, &|at| self.ground(at, cell.min(4.0)));
        let mut parts = vec![(MaterialId(0), ground)];
        if spot.level < 4 {
            let lift = if spot.level < 2 { 0.0 } else { 0.1 * cell as f32 };
            let strip = self.roads.strip([corner, DVec2::splat(side)], lift);
            if !strip.indices.is_empty() {
                parts.push((MaterialId(1), strip));
            }
        }
        let mut plants = Vec::new();
        let mut grown: Vec<Planted> = Vec::new();
        for growth in self.growths.iter().filter(|growth| spot.level < growth.levels) {
            grown.clear();
            let ground = |at| self.ground(at, 0.0);
            growth
                .rule
                .plant([corner, DVec2::splat(side)], &ground, &self.roads, &mut grown);
            let kind = growth.kind[usize::from(spot.level >= growth.simple_from)];
            plants.extend(grown.iter().map(|plant| (kind as usize, plant.transform())));
        }
        Tile {
            mesh: SceneMesh {
                parts,
                flexible: false,
            },
            plants,
        }
    }
}

impl TileHost for Host<'_> {
    type Tile = Tile;
    type Kept = Kept;

    fn prepare(&mut self, _: TileSpot, tile: &mut Tile) -> Result<Option<Kept>> {
        let Stage { gpu, renderer, .. } = &mut *self.stage;
        match renderer.add_mesh(gpu, &tile.mesh) {
            Ok(mesh) => Ok(Some(Kept {
                mesh: mesh.0,
                instances: Vec::with_capacity(tile.plants.len() + 1),
                plants: std::mem::take(&mut tile.plants),
            })),
            Err(error) if error.code == "gpu.pool_busy" => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn show(&mut self, spot: TileSpot, kept: &mut Kept, shown: bool) -> Result<()> {
        let renderer = &mut self.stage.renderer;
        if !shown {
            self.instances -= kept.instances.len();
            return kept
                .instances
                .drain(..)
                .try_for_each(|instance| renderer.remove_instance(InstanceId(instance)));
        }
        let corner = spot.corner(TILES.side);
        let corner = self
            .origin
            .local(Place::meters(DVec3::new(corner.x, 0.0, corner.y)));
        let corner = Affine3A::from_translation(corner);
        let own = (kept.mesh, Affine3A::IDENTITY);
        for (mesh, local) in std::iter::once(&own).chain(&kept.plants) {
            kept.instances
                .push((renderer.add_instance(&still(*mesh, corner * *local))?).0);
        }
        self.instances += kept.instances.len();
        self.most = self.most.max(self.instances);
        Ok(())
    }

    fn release(&mut self, _: TileSpot, kept: Kept) -> Result<()> {
        let Stage { gpu, renderer, .. } = &mut *self.stage;
        renderer.remove_mesh(gpu, MeshId(kept.mesh))
    }
}

fn still(mesh: usize, transform: Affine3A) -> Instance {
    Instance {
        mesh: MeshId(mesh),
        transform,
        visibility: Visibility::Solid,
        motion: Motion::Still,
    }
}

fn moved(mut mesh: Mesh, scale: Vec3, place: Vec3) -> Mesh {
    for vertex in &mut mesh.vertices {
        vertex.position = (Vec3::from(vertex.position) * scale + place).to_array();
    }
    mesh
}

fn cone(sides: u32, low: f32, high: f32, wide: f32) -> Mesh {
    let mut mesh = Mesh::default();
    for side in 0..sides {
        let corner = |side: u32| {
            let way = Quat::from_rotation_y(-(side as f32) / sides as f32 * std::f32::consts::TAU) * Vec3::X;
            (way * wide + Vec3::Y * low).to_array()
        };
        let (from, until, top) = (corner(side), corner(side + 1), [0.0, high, 0.0]);
        let edge = Vec3::from(until) - Vec3::from(from);
        let normal = (Vec3::from(top) - Vec3::from(from)).cross(edge).normalize();
        let normal = if normal.y < 0.0 { -normal } else { normal };
        mesh.quad([until, from, top, top], [[0.0; 2]; 4], normal.to_array());
    }
    mesh
}

fn scene() -> SceneDesc {
    let solid = |parts| SceneMesh {
        parts,
        flexible: false,
    };
    let mut crown = cone(9, 1.4, 4.6, 1.9);
    for (low, high, wide) in [(3.2, 6.2, 1.5), (5.0, 7.8, 1.0)] {
        let next = cone(9, low, high, wide);
        let first = crown.vertices.len() as u32;
        crown.vertices.extend(next.vertices);
        crown
            .indices
            .extend(next.indices.iter().map(|index| index + first));
    }
    let trunk = moved(block(vec3(0.16, 0.9, 0.16)), Vec3::ONE, Vec3::Y * 0.7);
    let round = |rings, scale| moved(ball(rings, 3.0), scale, Vec3::Y * 0.2);
    SceneDesc {
        materials: vec![
            colored([0.13, 0.2, 0.06], 0.95),
            colored([0.09, 0.09, 0.1], 0.8),
            colored([0.22, 0.14, 0.08], 0.9),
            colored([0.04, 0.12, 0.05], 0.85),
            colored([0.1, 0.2, 0.05], 0.9),
            colored([0.32, 0.31, 0.29], 0.9),
            colored([0.8, 0.8, 0.78], 0.5),
        ],
        meshes: vec![
            solid(vec![(MaterialId(2), trunk), (MaterialId(3), crown)]),
            solid(vec![(MaterialId(3), cone(5, 0.4, 7.6, 1.8))]),
            solid(vec![(MaterialId(4), round(6, vec3(1.0, 0.8, 1.0)))]),
            solid(vec![(MaterialId(5), round(4, vec3(1.0, 0.6, 0.8)))]),
            solid(vec![(
                MaterialId(6),
                moved(block(vec3(0.05, 0.5, 0.05)), Vec3::ONE, Vec3::Y * 0.4),
            )]),
        ],
        instances: vec![still(4, Affine3A::from_translation(Vec3::Y * -5000.0))],
        room: SceneRoom {
            instances: MOST_INSTANCES,
            meshes: TILES.most,
            parts: TILES.most * 2,
            materials: 0,
            lamps: 0,
            decals: 0,
            megabytes: 160,
            upload_megabytes: 8,
        },
        ..SceneDesc::default()
    }
}

struct Walk {
    frames: Vec<f32>,
    follows: Vec<f32>,
    timing: Timing,
    memory: Vec<u64>,
    late: usize,
    unsettled: usize,
}

fn walk(land: Arc<Land>, host: &mut Host<'_>, measured: bool) -> Result<Walk> {
    let begin = land.roads.length(0) * 0.2;
    let maker = land.clone();
    let mut tiles = Tiles::new(TILES, move |spot| maker.tile(spot))?;
    let steps = (LENGTH / SPEED) as usize;
    let mut walk = Walk {
        frames: Vec::with_capacity(steps),
        follows: Vec::with_capacity(steps),
        timing: Timing::default(),
        memory: Vec::new(),
        late: 0,
        unsettled: 0,
    };
    for frame in 0..steps + SETTLING {
        let step = frame.saturating_sub(SETTLING);
        let along = begin + (step as f64 * SPEED) as f32;
        let seen = |along: f32, above: f64| {
            let place = land.roads.walk(0, along);
            place.map(|(at, height)| Place::meters(DVec3::new(at.x, f64::from(height) + above, at.y)))
        };
        let missing = || Error::new("wandering.road", "the road is too short");
        let (eye, ahead) = seen(along, 2.6)
            .zip(seen(along + 45.0, 3.0))
            .ok_or_else(missing)?;
        let start = Instant::now();
        if let Some(shift) = host.origin.follow(host.origin.local(eye)) {
            host.stage.renderer.shift(shift);
        }
        host.stage.eye = host.origin.local(eye);
        host.stage.target = host.origin.local(ahead);
        if frame == 0 {
            while !tiles.is_settled() {
                tiles.follow(eye, host)?;
                host.stage.draw(None)?;
            }
        }
        tiles.follow(eye, host)?;
        let followed = start.elapsed().as_secs_f32() * 1000.0;
        host.stage.draw((frame >= SETTLING).then_some(&mut walk.timing))?;
        if frame < SETTLING {
            continue;
        }
        walk.follows.push(followed);
        walk.frames.push(start.elapsed().as_secs_f32() * 1000.0);
        walk.unsettled += usize::from(!tiles.is_settled());
        if step % (steps / PICTURES) == steps / PICTURES / 2 && !measured {
            host.stage
                .picture(&format!("walk-{}", step / (steps / PICTURES)))?;
        }
        if step % (steps / 10) == 0 {
            walk.memory.push(host.stage.gpu.reserved_memory() >> 20);
            println!(
                "  {:5.0} m: {} tiles, {} instances, pool {:?} MB",
                step as f64 * SPEED,
                tiles.count(),
                host.instances,
                host.stage.gpu.pool_bytes().map(|bytes| bytes >> 20)
            );
        }
    }
    walk.late = walk.frames.iter().filter(|frame| **frame > FRAME).count();
    tiles.clear(host)?;
    Ok(walk)
}

fn main() -> Result<()> {
    let measured = std::env::args().any(|argument| argument == "--measure");
    let start = Instant::now();
    let land = Arc::new(Land::new()?);
    println!("roads made in {:.1} ms", start.elapsed().as_secs_f32() * 1000.0);
    let mut stage = Stage::new("wandering")?;
    stage.load(&scene())?;
    let (at, height) = land.roads.walk(0, 0.0).unwrap_or_default();
    let origin = Origin::near(Place::meters(DVec3::new(at.x, f64::from(height), at.y)));
    stage.renderer.set_origin(origin);
    let mut host = Host {
        stage: &mut stage,
        origin,
        instances: 0,
        most: 0,
    };
    let mut walk = walk(land, &mut host, measured)?;
    let (left, most) = (host.instances, host.most);
    for (what, times) in [("follow", &mut walk.follows), ("frame", &mut walk.frames)] {
        times.sort_unstable_by(f32::total_cmp);
        let part = |share: f32| times[((times.len() - 1) as f32 * share) as usize];
        println!(
            "{what}: {:.2} ms in the middle, {:.2} ms 99 %, {:.2} ms at most",
            part(0.5),
            part(0.99),
            part(1.0)
        );
    }
    walk.timing
        .report(&["pool_copy", "pool_build", "animate", "tlas"]);
    let mut passes = std::mem::take(&mut walk.timing.passes);
    passes.sort_unstable_by(|one, two| two.1.total_cmp(&one.1));
    for (name, sum) in passes.iter().take(6) {
        println!("  {name} {:.2} ms", sum / walk.timing.frames as f32);
    }
    println!("{LENGTH} m in {} frames, {} late", walk.frames.len(), walk.late);
    println!(
        "frames with a coarser tile than wanted: {}, instances at most {most}",
        walk.unsettled
    );
    println!("reserved MB {:?}", walk.memory);
    if walk.memory.iter().any(|megabytes| *megabytes != walk.memory[0]) || left > 0 {
        return Err(Error::new("wandering.memory", "memory grows"));
    }
    if measured && walk.late > 0 {
        return Err(Error::new("wandering.late", "a frame was missed"));
    }
    stage.finish()
}
