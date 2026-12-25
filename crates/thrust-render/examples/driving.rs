#[path = "support/shown.rs"]
mod shown;
mod support;

use shown::{Shown, asked, facing, number};
use std::f32::consts::TAU;
use std::time::Instant;
use support::{block, colored, single};
use thrust_asset::{Mesh, Vertex, encode_normal};
use thrust_core::math::{Affine3A, Quat, Vec2, Vec3, vec2, vec3};
use thrust_core::{Error, Result};
use thrust_physics::{BodyDesc, Controls, RigidBodies, Shape, Surroundings, Terrain, VehicleDesc, WheelDesc};
use thrust_platform::{Flow, Host, Input, Key, Window, WindowConfig};
use thrust_render::{Environment, Instance, Material, Motion, SceneDesc, SceneMesh, Visibility};

const DELTA: f32 = 1.0 / 60.0;
const SIDE: usize = 257;
const SPACING: f32 = 2.0;
const HALF: f32 = (SIDE - 1) as f32 * SPACING * 0.5;
const ROAD: f32 = 4.5;
const RADIUS: f32 = 0.36;
const START: Vec3 = vec3(90.0, 0.0, 0.0);
const CRATE: f32 = 0.45;
const ROWS: usize = 4;
const STACKS: usize = 3;
const CRATES: usize = STACKS * ROWS * (ROWS + 1) / 2;
const WHEELS: usize = 4;
const CAR: usize = 2;
const SPRUNG: f32 = 0.24;

fn track(angle: f32) -> Vec2 {
    let reach = 90.0 + 22.0 * (angle * 3.0).sin() + 8.0 * (angle * 5.0).sin();
    vec2(angle.cos(), angle.sin()) * reach
}

fn beside(place: Vec2) -> (f32, f32) {
    let angle = place.y.atan2(place.x);
    let near = (-6..=6).map(|step| angle + step as f32 * 0.04);
    let near = near.map(|angle| (track(angle).distance(place), angle));
    near.min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((HALF, angle))
}

fn hills(place: Vec2) -> f32 {
    let wave = |scale: f32, turn: f32| (place.x * scale + turn).sin() * (place.y * scale * 1.3 - turn).cos();
    let far = ((place.length() - 100.0) / 120.0).clamp(0.0, 1.0);
    wave(0.021, 0.7) * 5.0 + wave(0.05, 2.0) * 1.6 + far * far * 26.0
}

fn height(place: Vec2) -> f32 {
    let (away, angle) = beside(place);
    let share = ((away - ROAD) / 14.0).clamp(0.0, 1.0);
    let smooth = share * share * (3.0 - 2.0 * share);
    let level = hills(track(angle)) * 0.55;
    let jump = ((angle - 1.9) / 0.09).clamp(0.0, 1.0) * f32::from(angle < 1.99) * 1.5;
    level + (hills(place) - level) * smooth + jump * (1.0 - smooth)
}

fn spot(column: usize, row: usize) -> Vec2 {
    vec2(column as f32, row as f32) * SPACING - HALF
}

fn level(heights: &[f32], place: Vec2) -> f32 {
    let cell = ((place + HALF) / SPACING).clamp(Vec2::ZERO, Vec2::splat(SIDE as f32 - 1.001));
    let (column, row) = (cell.x as usize, cell.y as usize);
    let part = cell.fract();
    let edge = |row: usize| {
        let first = row * SIDE + column;
        heights[first] + (heights[first + 1] - heights[first]) * part.x
    };
    edge(row) + (edge(row + 1) - edge(row)) * part.y
}

fn grid(columns: usize, rows: usize, at: impl Fn(usize, usize) -> Vec3) -> Mesh {
    let mut mesh = Mesh::default();
    for index in 0..columns * rows {
        let (column, row) = (index % columns, index / columns);
        let across = at((column + 1).min(columns - 1), row) - at(column.saturating_sub(1), row);
        let along = at(column, (row + 1).min(rows - 1)) - at(column, row.saturating_sub(1));
        let place = at(column, row);
        mesh.vertices.push(Vertex {
            position: place.to_array(),
            normal: encode_normal(along.cross(across).normalize().to_array()),
            uv: [place.x * 0.25, place.z * 0.25],
        });
    }
    for corner in (0..columns * (rows - 1)).filter(|index| index % columns + 1 < columns) {
        let [a, b] = [corner as u32, (corner + columns) as u32];
        mesh.indices.extend([a, b, a + 1, a + 1, b, b + 1]);
    }
    mesh
}

fn ground(heights: &[f32]) -> SceneMesh {
    let land = grid(SIDE, SIDE, |column, row| {
        let place = spot(column, row);
        vec3(place.x, heights[row * SIDE + column], place.y)
    });
    let road = grid(9, 901, |column, row| {
        let angle = row as f32 / 900.0 * TAU;
        let ahead = (track(angle + 0.004) - track(angle - 0.004)).normalize();
        let side = vec2(ahead.y, -ahead.x) * (ROAD * (1.0 - column as f32 / 4.0));
        let place = track(angle) + side;
        vec3(place.x, level(heights, place) + 0.04, place.y)
    });
    SceneMesh {
        parts: vec![(0, land), (1, road)],
        flexible: false,
    }
}

fn add_block(mesh: &mut Mesh, half: Vec3, turn: Affine3A) {
    let part = block(half);
    let first = mesh.vertices.len() as u32;
    mesh.vertices.extend(part.vertices.iter().map(|vertex| {
        let normal = thrust_asset::decode_normal(vertex.normal);
        Vertex {
            position: turn.transform_point3(vertex.position.into()).to_array(),
            normal: encode_normal(turn.transform_vector3(normal.into()).normalize().to_array()),
            uv: vertex.uv,
        }
    }));
    mesh.indices
        .extend(part.indices.iter().map(|index| index + first));
}

fn body() -> SceneMesh {
    let at = |x, y, z| Affine3A::from_translation(vec3(x, y, z));
    let mut paint = Mesh::default();
    add_block(&mut paint, vec3(0.88, 0.2, 2.05), at(0.0, 0.1, 0.0));
    add_block(&mut paint, vec3(0.8, 0.09, 0.95), at(0.0, 0.36, 0.95 - 1.95));
    add_block(&mut paint, vec3(0.68, 0.04, 0.72), at(0.0, 0.9, 0.35));
    add_block(&mut paint, vec3(0.8, 0.09, 0.42), at(0.0, 0.36, 1.55));
    add_block(&mut paint, vec3(0.78, 0.03, 0.16), at(0.0, 0.72, 1.95));
    let mut glass = Mesh::default();
    add_block(&mut glass, vec3(0.7, 0.25, 0.85), at(0.0, 0.62, 0.3));
    let mut dark = Mesh::default();
    add_block(&mut dark, vec3(0.9, 0.08, 2.1), at(0.0, -0.12, 0.0));
    add_block(&mut dark, vec3(0.6, 0.14, 0.05), at(0.0, 0.56, 1.95));
    let [mut front, mut back] = [Mesh::default(), Mesh::default()];
    for side in [-0.62, 0.62] {
        add_block(&mut front, vec3(0.16, 0.06, 0.02), at(side, 0.16, -2.05));
        add_block(&mut back, vec3(0.2, 0.05, 0.02), at(side, 0.18, 2.05));
    }
    SceneMesh {
        parts: vec![(2, paint), (3, glass), (4, dark), (6, front), (7, back)],
        flexible: false,
    }
}

fn wheel() -> SceneMesh {
    let mut tyre = Mesh::default();
    let sides = 32;
    let rim = |index: u32, x: f32| {
        let (sin, cos) = (index as f32 / sides as f32 * TAU).sin_cos();
        (vec3(x, sin * RADIUS, cos * RADIUS), vec3(0.0, sin, cos))
    };
    for index in 0..sides {
        let first = tyre.vertices.len() as u32;
        for (step, x) in [
            (index, -0.12),
            (index, 0.12),
            (index + 1, 0.12),
            (index + 1, -0.12),
        ] {
            let (position, normal) = rim(step, x);
            tyre.vertices.push(Vertex {
                position: position.to_array(),
                normal: encode_normal(normal.to_array()),
                uv: [0.0; 2],
            });
        }
        tyre.indices
            .extend([first, first + 1, first + 2, first, first + 2, first + 3]);
        for x in [-0.12, 0.12] {
            let first = tyre.vertices.len() as u32;
            let next = if x > 0.0 {
                [index + 1, index]
            } else {
                [index, index + 1]
            };
            let corners = [vec3(x, 0.0, 0.0), rim(next[0], x).0, rim(next[1], x).0];
            tyre.vertices.extend(corners.map(|corner| Vertex {
                position: corner.to_array(),
                normal: encode_normal([x.signum(), 0.0, 0.0]),
                uv: [0.0; 2],
            }));
            tyre.indices.extend([first, first + 1, first + 2]);
        }
    }
    let mut spokes = Mesh::default();
    for step in 0..5 {
        let turn = Affine3A::from_rotation_x(step as f32 / 5.0 * TAU);
        let out = Affine3A::from_translation(Vec3::Y * 0.12);
        add_block(&mut spokes, vec3(0.128, 0.12, 0.03), turn * out);
    }
    SceneMesh {
        parts: vec![(5, tyre), (8, spokes)],
        flexible: false,
    }
}

fn hull() -> Result<Shape> {
    let corner = |index: usize, bit: usize| if index >> bit & 1 == 0 { -1.0 } else { 1.0 };
    let low = (0..8).map(|index| {
        let half = vec3(0.88, 0.22, 2.05);
        vec3(corner(index, 0), corner(index, 1), corner(index, 2)) * half + Vec3::Y * 0.1
    });
    let high = (0..4).map(|index| vec3(corner(index, 0) * 0.66, 0.92, corner(index, 1) * 0.7 + 0.35));
    let points: Vec<_> = low.chain(high).collect();
    Shape::hull(points.into_iter()).ok_or_else(|| Error::new("driving.hull", "the car has no volume"))
}

fn crate_place(index: usize) -> Vec3 {
    let (stack, mut left) = (index / (CRATES / STACKS), index % (CRATES / STACKS));
    let mut row = 0;
    while left >= ROWS - row {
        left -= ROWS - row;
        row += 1;
    }
    let angle = [0.75f32, 2.9, 4.6][stack];
    let middle = track(angle);
    let across = middle.normalize();
    let shift = (left as f32 - (ROWS - row - 1) as f32 * 0.5) * CRATE * 2.1;
    let place = middle + across * shift;
    vec3(
        place.x,
        height(middle) + CRATE * (1.02 + 2.01 * row as f32),
        place.y,
    )
}

struct Game {
    heights: Vec<f32>,
    bodies: RigidBodies,
    crates: Vec<usize>,
    car: usize,
    shown: Option<Shown>,
    eye: Option<Vec3>,
    last: Instant,
    drawn: u32,
}

impl Game {
    fn new() -> Result<Self> {
        let heights = (0..SIDE * SIDE).map(|index| height(spot(index % SIDE, index / SIDE)));
        let mut game = Self {
            heights: heights.collect(),
            bodies: RigidBodies::new(0.2, 1.7),
            crates: Vec::new(),
            car: 0,
            shown: None,
            eye: None,
            last: Instant::now(),
            drawn: 0,
        };
        game.build()?;
        Ok(game)
    }

    fn build(&mut self) -> Result<()> {
        self.bodies = RigidBodies::new(0.2, 1.7);
        self.bodies.surround(Surroundings {
            water: None,
            fastest: 40.0,
        });
        self.bodies.add_terrain(&Terrain {
            heights: &self.heights,
            columns: SIDE,
            origin: vec3(-HALF, 0.0, -HALF),
            spacing: SPACING,
        });
        let desc = BodyDesc {
            rotation: Quat::IDENTITY,
            position: Vec3::ZERO,
            mass: 25.0,
            friction: 0.6,
            bounce: 0.1,
            drag: 0.1,
            buoyancy: 1.0,
        };
        let corner = |index: usize, bit: usize| if index >> bit & 1 == 0 { -CRATE } else { CRATE };
        let corners = (0..8).map(|index| vec3(corner(index, 0), corner(index, 1), corner(index, 2)));
        let shape = Shape::hull(corners).ok_or_else(|| Error::new("driving.crate", "no volume"))?;
        let bodies = &mut self.bodies;
        let crates = (0..CRATES).map(|index| {
            let position = crate_place(index);
            let rotation = Quat::from_rotation_y(-position.z.atan2(position.x));
            bodies.add(
                &shape,
                BodyDesc {
                    position,
                    rotation,
                    ..desc
                },
            )
        });
        self.crates = crates.collect();
        let wheels = [(-1.0, -1.28), (1.0, -1.28), (-1.0, 1.32), (1.0, 1.32)].map(|(x, z)| WheelDesc {
            mount: vec3(x * 0.82, 0.12, z),
            radius: RADIUS,
            travel: SPRUNG,
            steers: z < 0.0,
            driven: true,
            handbrake: z > 0.0,
        });
        let start = vec2(START.x, START.z);
        self.car = self.bodies.add_vehicle(&VehicleDesc {
            shape: &hull()?,
            body: BodyDesc {
                rotation: Quat::from_rotation_y(std::f32::consts::PI),
                position: vec3(start.x, height(start) + 0.7, start.y),
                mass: 1250.0,
                friction: 0.35,
                ..desc
            },
            center: vec3(0.0, -0.1, -0.05),
            wheels: &wheels,
            sag: 0.42,
            damping: 0.45,
            grip: 1.15,
            force: 9500.0,
            power: 190_000.0,
            fastest: 58.0,
            brake: 17_000.0,
            steering: 0.6,
        });
        self.eye = None;
        Ok(())
    }

    fn scene(&self) -> SceneDesc {
        let metal = |color, roughness, metal| Material {
            metal,
            ..colored(color, roughness)
        };
        let light = |color, glow| Material {
            emissive: glow,
            ..colored(color, 0.4)
        };
        let guided = |mesh| Instance {
            mesh,
            transform: Affine3A::from_translation(START),
            visibility: Visibility::Solid,
            motion: Motion::Guided,
        };
        let still = |mesh| Instance {
            motion: Motion::Still,
            transform: Affine3A::IDENTITY,
            ..guided(mesh)
        };
        let mut instances = vec![still(0), guided(1)];
        instances.extend((0..WHEELS).map(|_| guided(2)));
        instances.extend((0..CRATES).map(|_| guided(3)));
        SceneDesc {
            materials: vec![
                colored([0.13, 0.2, 0.06], 0.95),
                colored([0.11, 0.11, 0.115], 0.85),
                metal([0.62, 0.05, 0.03], 0.25, 0.3),
                colored([0.02, 0.025, 0.03], 0.08),
                colored([0.03; 3], 0.6),
                colored([0.025; 3], 0.9),
                light([1.0, 0.95, 0.85], 2.0),
                light([0.9, 0.04, 0.02], 1.0),
                metal([0.7, 0.71, 0.73], 0.3, 1.0),
                colored([0.5, 0.32, 0.15], 0.75),
            ],
            meshes: vec![
                ground(&self.heights),
                body(),
                wheel(),
                single(9, block(Vec3::splat(CRATE))),
            ],
            instances,
            ..SceneDesc::default()
        }
    }

    fn step(&mut self, shown: &mut Shown, controls: Controls, delta: f32) -> (Vec3, Quat) {
        self.bodies.drive(self.car, controls);
        self.bodies.advance(delta, None, |_, _| {});
        let body = self.bodies.vehicle_body(self.car);
        let car = self.bodies.shown(body);
        shown.renderer.guide(1, Some(car));
        for (index, wheel) in self.bodies.wheels(self.car).enumerate() {
            shown.renderer.guide(CAR + index, Some(wheel.place));
        }
        for (index, body) in self.crates.iter().enumerate() {
            shown
                .renderer
                .guide(CAR + WHEELS + index, Some(self.bodies.shown(*body)));
        }
        let middle = Vec3::from(car.translation) + Vec3::Y * 0.9;
        let heading = (car.transform_vector3(Vec3::NEG_Z) * vec3(1.0, 0.0, 1.0)).normalize_or(Vec3::X);
        let moving = self.bodies.velocity(body) * vec3(1.0, 0.0, 1.0);
        let behind = (heading + moving * 0.06).normalize_or(heading);
        let goal = middle - behind * 6.2 + Vec3::Y * 1.5;
        let mut eye = self.eye.unwrap_or(goal);
        eye = eye.lerp(goal, 1.0 - (-delta * 6.0).exp());
        eye = middle + (eye - middle).clamp_length(4.0, 9.0);
        eye.y = eye.y.max(height(vec2(eye.x, eye.z)) + 0.6);
        self.eye = Some(eye);
        (eye, facing((middle + heading * 2.0 - eye).normalize(), Vec3::Y))
    }

    fn play(&mut self, shown: &mut Shown, window: Option<&Window>, input: &Input, delta: f32) -> Result<()> {
        if input.pressed(Key::Weather) {
            self.build()?;
        }
        let controls = Controls {
            throttle: input.axis(Key::Back, Key::Forward),
            brake: 0.0,
            steer: input.axis(Key::Right, Key::Left),
            handbrake: input.held(Key::Up),
        };
        let view = self.step(shown, controls, delta);
        let speed = format!("{:.0} km/h", self.bodies.vehicle_speed(self.car).abs() * 3.6);
        shown.lines(&["WASD drive   Space handbrake   R start again   F11 full screen   Esc quit"]);
        let [width, high] = shown.size.map(|side| side as f32);
        shown.write(&speed, [width * 0.5 - high * 0.07, high * 0.94], 34.0, 235);
        let environment = Environment {
            hour: 16.6,
            cloud_cover: 0.35,
            ..Environment::default()
        };
        shown.draw(window, view, &environment, delta)
    }
}

impl Host for Game {
    fn start(&mut self, window: &Window) -> Result<()> {
        self.shown = Some(Shown::new(Some(window), "driving", &self.scene())?);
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

fn drive_alone() -> Result<()> {
    let mut game = Game::new()?;
    let mut shown = Shown::new(None, "driving", &game.scene())?;
    let mut input = Input::default();
    let (mut angle, mut lost, mut flown) = (0.0f32, 0.0f32, 0);
    let frames = 2400;
    for frame in 0..frames {
        let car = game.bodies.shown(game.bodies.vehicle_body(game.car));
        let place = vec2(car.translation.x, car.translation.z);
        let (away, now) = beside(place);
        angle += (now - angle + TAU * 0.5).rem_euclid(TAU) - TAU * 0.5;
        lost = lost.max(away);
        let speed = game.bodies.vehicle_speed(game.car);
        let ahead = track(now + 0.05 + speed * 0.008) - place;
        let local = car.inverse().transform_vector3(vec3(ahead.x, 0.0, ahead.y));
        input.set(Key::Left, local.x < -0.06 * ahead.length());
        input.set(Key::Right, local.x > 0.06 * ahead.length());
        input.set(Key::Forward, speed < 17.0);
        game.play(&mut shown, None, &input, DELTA)?;
        input.end_frame();
        flown += usize::from(game.bodies.wheels(game.car).all(|wheel| wheel.ground.is_none()));
        if [90, 260, 700, 1100, 1700].contains(&frame) {
            shown.save(&format!("drive-{frame:04}"))?;
        }
    }
    println!(
        "drove {:.2} rounds in {:.0} s, at most {lost:.1} m from the middle, {flown} frames in the air",
        angle / TAU,
        frames as f32 * DELTA
    );
    if angle < TAU * 0.6 {
        return Err(Error::new(
            "driving.round",
            "the car did not get around the track",
        ));
    }
    shown.finish()
}

fn main() -> Result<()> {
    if asked("--check") {
        return drive_alone();
    }
    let config = WindowConfig {
        title: "Thrust driving".into(),
        width: 1600,
        height: 900,
    };
    thrust_platform::run(config, &mut Game::new()?)
}
