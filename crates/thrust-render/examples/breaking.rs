#[path = "support/shown.rs"]
mod shown;
mod support;

use shown::{Shown, asked, number};
use std::time::Instant;
use support::{Stage, ball, colored, floor, place, single};
use thrust_asset::{Mesh, Shard, seeds, shatter};
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_physics::{BodyDesc, BreakDesc, Piece, RigidBodies, Seam, Shape, Surroundings};
use thrust_platform::{Flow, Host, Input, Key, Window, WindowConfig};
use thrust_render::{Environment, Instance, Material, Motion, SceneDesc, SceneMesh, Visibility};

const DELTA: f32 = 1.0 / 60.0;
const FRAMES: u32 = 300;
const SHOWN: [u32; 8] = [20, 34, 38, 48, 75, 110, 150, 299];
const BALL: f32 = 0.16;
const ROWS: usize = 4;
const BALLS: usize = 24;
const EYE: Vec3 = vec3(0.0, 1.7, 0.0);
const START: Vec3 = vec3(0.4, 0.0, 6.5);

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

fn add(bodies: &mut RigidBodies, thing: &Thing, away: Vec3, shards: &[Shard]) -> Result<usize> {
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
        position: thing.place + away,
        friction: 0.7,
        bounce: 0.1,
        drag: 0.2,
        buoyancy: 1.0,
        reach: thing.reach,
    };
    Ok(bodies.add_breakable(&pieces, &seams, &desc))
}

fn materials() -> Vec<Material> {
    vec![
        colored([0.35, 0.36, 0.37], 0.8),
        colored([0.55, 0.16, 0.09], 0.85),
        colored([0.42, 0.34, 0.29], 0.95),
        colored([0.25, 0.55, 0.5], 0.08),
        colored([0.5, 0.3, 0.12], 0.6),
        colored([0.7, 0.5, 0.27], 0.8),
        colored([0.05; 3], 0.35),
    ]
}

fn ground() -> RigidBodies {
    let mut bodies = RigidBodies::new(0.2, 1.7);
    bodies.surround(Surroundings {
        water: None,
        fastest: 40.0,
    });
    bodies.add_wall(vec3(0.0, -0.5, 0.0), vec3(40.0, 0.5, 40.0), 0.0);
    bodies
}

fn throwable(bodies: &mut RigidBodies, position: Vec3) -> usize {
    let desc = BodyDesc {
        rotation: Quat::IDENTITY,
        position,
        mass: 40.0,
        friction: 0.5,
        bounce: 0.1,
        drag: 0.1,
        buoyancy: 1.0,
    };
    bodies.add(&Shape::ball(Vec3::ZERO, BALL), desc)
}

struct Yard {
    shards: Vec<Vec<Shard>>,
    bodies: RigidBodies,
    things: Vec<(usize, usize)>,
    balls: Vec<usize>,
}

impl Yard {
    fn new() -> Result<Self> {
        let shards = (0..THINGS.len() * ROWS).map(|index| {
            let thing = &THINGS[index % THINGS.len()];
            let whole = block(thing.half);
            shatter(&whole, &seeds(&whole, thing.count, thing.focus, index as u64 + 5))
        });
        let mut yard = Self {
            shards: shards.collect(),
            bodies: ground(),
            things: Vec::new(),
            balls: Vec::new(),
        };
        yard.build()?;
        Ok(yard)
    }

    fn away(index: usize) -> Vec3 {
        let row = index / THINGS.len();
        let lower = if index % THINGS.len() == 2 { -2.25 } else { 0.0 };
        vec3(row as f32 % 2.0 * 0.8, lower, row as f32 * -3.5)
    }

    fn build(&mut self) -> Result<()> {
        self.bodies = ground();
        self.things.clear();
        let mut first = 1 + BALLS;
        for (index, shards) in self.shards.iter().enumerate() {
            let thing = &THINGS[index % THINGS.len()];
            let id = add(&mut self.bodies, thing, Self::away(index), shards)?;
            self.things.push((id, first));
            first += shards.len();
        }
        let balls = (0..BALLS).map(|index| {
            let place = vec3(index as f32 * 0.5 - 6.0, BALL, 12.0);
            throwable(&mut self.bodies, place)
        });
        self.balls = balls.collect();
        Ok(())
    }

    fn scene(&self) -> SceneDesc {
        let mut meshes = vec![floor(0, 40.0), single(6, ball(24, 0.0))];
        let mut instances = vec![place(0, Vec3::ZERO)];
        instances.extend((0..BALLS).map(|_| guided(1, Vec3::ZERO)));
        for (index, shards) in self.shards.iter().enumerate() {
            let thing = &THINGS[index % THINGS.len()];
            for shard in shards {
                instances.push(guided(
                    meshes.len(),
                    thing.place + Self::away(index) + shard.center,
                ));
                let parts = [
                    (thing.materials[0], shard.outside.clone()),
                    (thing.materials[1], shard.inside.clone()),
                ];
                let parts = parts.into_iter().filter(|(_, mesh)| !mesh.indices.is_empty());
                meshes.push(SceneMesh {
                    parts: parts.collect(),
                    flexible: false,
                });
            }
        }
        SceneDesc {
            materials: materials(),
            meshes,
            instances,
            ..SceneDesc::default()
        }
    }
}

struct Game {
    yard: Yard,
    shown: Option<Shown>,
    feet: Vec3,
    fall: f32,
    view: [f32; 2],
    next: usize,
    last: Instant,
    drawn: u32,
}

impl Game {
    fn new() -> Result<Self> {
        Ok(Self {
            yard: Yard::new()?,
            shown: None,
            feet: START,
            fall: 0.0,
            view: [0.0; 2],
            next: 0,
            last: Instant::now(),
            drawn: 0,
        })
    }

    fn walk(&mut self, input: &Input, delta: f32) -> Quat {
        self.view[0] -= input.look[0] * 0.0022;
        self.view[1] = (self.view[1] - input.look[1] * 0.0022).clamp(-1.5, 1.5);
        let turn = Quat::from_rotation_y(self.view[0]);
        let wish = turn
            * vec3(
                input.axis(Key::Left, Key::Right),
                0.0,
                input.axis(Key::Forward, Key::Back),
            )
            .clamp_length_max(1.0);
        let pace = if input.held(Key::Sprint) { 7.0 } else { 3.5 };
        let way = wish.normalize_or_zero();
        let blocked = way != Vec3::ZERO && {
            let heights = [0.4, 1.0, 1.6].map(|height| self.feet + Vec3::Y * height);
            let mut heights = heights.into_iter();
            heights.any(|place| self.yard.bodies.aim(place, way, 0.45).is_some())
        };
        if !blocked {
            self.feet += wish * pace * delta;
        }
        if self.feet.y <= 0.0 && input.pressed(Key::Up) {
            self.fall = 4.5;
        }
        self.fall -= 9.81 * delta;
        self.feet.y += self.fall * delta;
        if self.feet.y <= 0.0 {
            (self.feet.y, self.fall) = (0.0, 0.0);
        }
        turn * Quat::from_rotation_x(self.view[1])
    }

    fn step(&mut self, shown: &mut Shown, input: &Input, delta: f32) -> Result<(Vec3, Quat)> {
        let turn = self.walk(input, delta);
        let eye = self.feet + EYE;
        if input.pressed(Key::Weather) {
            self.yard.build()?;
        }
        let bodies = &mut self.yard.bodies;
        if input.pressed(Key::Click) || input.pressed(Key::Interact) {
            let ball = self.yard.balls[self.next % BALLS];
            let ahead = turn * Vec3::NEG_Z;
            bodies.put(ball, Quat::IDENTITY, eye + ahead * 0.6);
            bodies.release(ball, ahead * 20.0 + Vec3::Y, Vec3::ZERO);
            self.next += 1;
        }
        bodies.advance(delta, Some(self.feet), |_, _| {});
        for (index, ball) in self.yard.balls.iter().enumerate() {
            let place = bodies.shown(*ball) * Affine3A::from_scale(Vec3::splat(BALL));
            shown.renderer.guide(index + 1, Some(place));
        }
        for (id, first) in &self.yard.things {
            bodies.pieces(*id, |piece, place| {
                shown.renderer.guide(first + piece, Some(place))
            });
        }
        Ok((eye, turn))
    }

    fn play(&mut self, shown: &mut Shown, window: Option<&Window>, input: &Input, delta: f32) -> Result<()> {
        let (eye, turn) = self.step(shown, input, delta)?;
        let start = if input.captured {
            ""
        } else {
            "Click to look around with the mouse. Esc frees it, Esc again quits"
        };
        let help =
            "Click throw a ball   WASD walk   Shift run   Space jump   R build again   F11 full screen";
        shown.lines(&[help, start]);
        let size = shown.size.map(|size| size as f32 * 0.5);
        shown.write("+", [size[0] - 6.0, size[1] + 7.0], 20.0, 200);
        let environment = Environment {
            hour: 11.0,
            cloud_cover: 0.2,
            ..Environment::default()
        };
        shown.draw(window, (eye, turn), &environment, delta)
    }
}

impl Host for Game {
    fn start(&mut self, window: &Window) -> Result<()> {
        self.shown = Some(Shown::new(Some(window), "breaking", &self.yard.scene())?);
        self.last = Instant::now();
        Ok(())
    }

    fn frame(&mut self, window: &Window, input: &Input) -> Result<Flow> {
        let Some(mut shown) = self.shown.take() else {
            return Ok(Flow::Exit);
        };
        let delta = self.last.elapsed().as_secs_f32().min(0.05);
        self.last = Instant::now();
        if shown.follow(window)? {
            self.play(&mut shown, Some(window), input, delta)?;
            self.drawn += 1;
        }
        let done = number("--frames=") == Some(self.drawn);
        if done {
            shown.finish()?;
        }
        self.shown = Some(shown);
        Ok(if done { Flow::Exit } else { Flow::Continue })
    }
}

fn play_alone() -> Result<()> {
    let mut game = Game::new()?;
    let mut shown = Shown::new(None, "breaking", &game.yard.scene())?;
    let mut input = Input::default();
    let whole: usize = game
        .yard
        .things
        .iter()
        .map(|(id, _)| game.yard.bodies.seams(*id))
        .sum();
    for frame in 0..420 {
        input.set(Key::Click, frame % 40 == 20);
        input.look[0] = if frame % 40 == 5 {
            [150.0, -300.0, 150.0][frame / 40 % 3]
        } else {
            0.0
        };
        input.set(Key::Forward, frame > 300);
        game.play(&mut shown, None, &input, DELTA)?;
        input.end_frame();
        if [10, 100, 280, 419].contains(&frame) {
            shown.save(&format!("play-{frame:03}"))?;
        }
    }
    let left: usize = game
        .yard
        .things
        .iter()
        .map(|(id, _)| game.yard.bodies.seams(*id))
        .sum();
    println!("playing broke {} of {whole} seams", whole - left);
    if left == whole {
        return Err(Error::new("breaking.play", "no ball broke anything"));
    }
    shown.finish()
}

fn main() -> Result<()> {
    if asked("--check") {
        play_alone()?;
        return check();
    }
    let config = WindowConfig {
        title: "Thrust breaking".into(),
        width: 1600,
        height: 900,
    };
    thrust_platform::run(config, &mut Game::new()?)
}

fn check() -> Result<()> {
    let mut stage = Stage::new("breaking")?;
    (stage.eye, stage.target) = (vec3(1.4, 2.0, 6.4), vec3(0.3, 1.0, 0.0));
    let mut meshes = vec![floor(0, 40.0), single(6, ball(24, 0.0))];
    let mut instances = vec![place(0, Vec3::ZERO)];
    instances.extend([guided(1, Vec3::ZERO), guided(1, Vec3::ZERO)]);
    let mut bodies = ground();
    let start = Instant::now();
    let mut things = Vec::new();
    for (index, thing) in THINGS.iter().enumerate() {
        let whole = block(thing.half);
        let seeds = seeds(&whole, thing.count, thing.focus, index as u64 + 5);
        let shards = shatter(&whole, &seeds);
        things.push((add(&mut bodies, thing, Vec3::ZERO, &shards)?, instances.len()));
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
    let balls = [vec3(-1.6, 1.3, 7.0), vec3(1.4, 1.2, 7.0)].map(|place| throwable(&mut bodies, place));
    let whole: Vec<_> = things.iter().map(|(id, _)| bodies.seams(*id)).collect();
    stage.load(&SceneDesc {
        materials: materials(),
        meshes,
        instances,
        ..SceneDesc::default()
    })?;
    let (mut most, mut sum) = (0.0_f32, 0.0);
    for frame in 0..FRAMES {
        if frame == 5 {
            let falling = bodies.piece_body(things[2].0, 0);
            bodies.release(falling, Vec3::ZERO, vec3(0.8, 0.0, 1.1));
            for ball in balls {
                bodies.release(ball, vec3(0.0, 1.5, -17.0), Vec3::ZERO);
            }
        }
        let start = Instant::now();
        bodies.advance(DELTA, None, |_, _| {});
        let spent = start.elapsed().as_secs_f32() * 1000.0;
        (most, sum) = (most.max(spent), sum + spent);
        for (index, ball) in balls.iter().enumerate() {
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
