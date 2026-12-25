#[path = "support/shown.rs"]
mod shown;
mod support;

use shown::{Shown, asked, facing, number};
use std::time::Instant;
use support::{ball, block, colored, floor, place, single};
use thrust_asset::{Mesh, Vertex, decode_normal, encode_normal};
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_physics::{BodyDesc, RigidBodies, Shape, SoftDesc, Terrain};
use thrust_platform::{Flow, Host, Input, Key, Window, WindowConfig};
use thrust_render::{Environment, Instance, Material, Motion, SceneDesc, SceneMesh, Visibility};

const DELTA: f32 = 1.0 / 60.0;
const SHOTS: usize = 6;
const SHOT: f32 = 0.18;
const CRATE: Vec3 = vec3(0.45, 0.2, 0.45);
const PANEL: Vec3 = vec3(1.0, 0.7, 0.03);
const PANEL_AT: Vec3 = vec3(2.2, 1.0, 0.0);
const SOFTS: usize = 4;
const LOOSE: usize = SHOTS + 1;

struct Thing {
    mesh: Mesh,
    normals: Vec<Vec3>,
    desc: SoftDesc,
}

fn sheet(half: Vec3, cells: [usize; 2]) -> Mesh {
    let mut mesh = Mesh::default();
    for side in [1.0f32, -1.0] {
        let first = mesh.vertices.len() as u32;
        let [columns, rows] = cells;
        for index in 0..(columns + 1) * (rows + 1) {
            let across = (index % (columns + 1)) as f32 / columns as f32;
            let up = (index / (columns + 1)) as f32 / rows as f32;
            mesh.vertices.push(Vertex {
                position: (vec3((across * 2.0 - 1.0) * side, up * 2.0 - 1.0, side) * half).to_array(),
                normal: encode_normal([0.0, 0.0, side]),
                uv: [across, up],
            });
        }
        let wide = columns as u32 + 1;
        for corner in (0..wide * rows as u32).filter(|corner| corner % wide + 1 < wide) {
            let a = first + corner;
            mesh.indices
                .extend([a, a + 1, a + wide + 1, a, a + wide + 1, a + wide]);
        }
    }
    mesh
}

fn things() -> [Thing; SOFTS] {
    let thing = |mesh: Mesh, desc: SoftDesc| Thing {
        normals: mesh
            .vertices
            .iter()
            .map(|vertex| Vec3::from_array(decode_normal(vertex.normal)))
            .collect(),
        mesh,
        desc,
    };
    let scaled = |scale: f32| {
        let mut mesh = ball(40, 0.0);
        for vertex in &mut mesh.vertices {
            vertex.position = vertex.position.map(|side| side * scale);
        }
        mesh
    };
    let round = |x: f32, y: f32, stiffness: f32, bounce: f32| SoftDesc {
        position: vec3(x, y, 0.4),
        mass: 4.0,
        cell: 0.14,
        stiffness,
        bounce,
        ..SoftDesc::default()
    };
    [
        thing(scaled(0.42), round(-2.6, 0.45, 1.2e4, 0.0)),
        thing(scaled(0.3), round(-1.0, 2.2, 5e4, 0.6)),
        thing(
            block(Vec3::splat(0.32)),
            SoftDesc {
                rotation: Quat::from_rotation_z(0.6) * Quat::from_rotation_x(0.4),
                damping: 1.0,
                ..round(0.2, 1.7, 6e3, 0.0)
            },
        ),
        thing(
            sheet(PANEL, [40, 28]),
            SoftDesc {
                position: PANEL_AT,
                mass: 12.0,
                cell: 0.1,
                stiffness: 6e6,
                fullness: 0.3,
                damping: 25.0,
                yields: 0.015,
                deepest: 0.9,
                ..SoftDesc::default()
            },
        ),
    ]
}

fn scene(things: &[Thing]) -> SceneDesc {
    let still = |mesh, position: Vec3, motion| Instance {
        mesh,
        transform: Affine3A::from_translation(position),
        visibility: Visibility::Solid,
        motion,
    };
    let mut meshes: Vec<SceneMesh> = things
        .iter()
        .enumerate()
        .map(|(index, thing)| SceneMesh {
            flexible: true,
            ..single(index, thing.mesh.clone())
        })
        .collect();
    meshes.push(single(4, block(CRATE)));
    let mut shot = ball(24, 0.0);
    for vertex in &mut shot.vertices {
        vertex.position = vertex.position.map(|side| side * SHOT);
    }
    meshes.push(single(5, shot));
    meshes.push(floor(6, 40.0));
    meshes.push(single(5, block(vec3(0.05, 0.85, 0.05))));
    let mut instances = vec![still(SOFTS, lid(), Motion::Guided)];
    instances.extend((0..SHOTS).map(|_| still(SOFTS + 1, Vec3::Y * -5.0, Motion::Guided)));
    instances.extend((0..SOFTS).map(|mesh| still(mesh, Vec3::ZERO, Motion::Still)));
    instances.push(place(SOFTS + 2, Vec3::ZERO));
    instances.extend([-1.0, 1.0].map(|side| place(SOFTS + 3, post(side))));
    SceneDesc {
        materials: vec![
            colored([0.75, 0.12, 0.1], 0.35),
            colored([0.1, 0.35, 0.7], 0.3),
            colored([0.2, 0.62, 0.25], 0.15),
            Material {
                metal: 1.0,
                ..colored([0.72, 0.73, 0.75], 0.32)
            },
            colored([0.5, 0.34, 0.18], 0.75),
            colored([0.09, 0.09, 0.1], 0.4),
            colored([0.42, 0.42, 0.41], 0.8),
        ],
        meshes,
        instances,
        ..SceneDesc::default()
    }
}

fn lid() -> Vec3 {
    vec3(-2.6, 1.8, 0.4)
}

fn post(side: f32) -> Vec3 {
    PANEL_AT + vec3(side * (PANEL.x + 0.05), -0.15, 0.0)
}

struct Game {
    shown: Option<Shown>,
    bodies: RigidBodies,
    things: [Thing; SOFTS],
    fired: usize,
    view: [f32; 2],
    last: Instant,
    drawn: u32,
    physics: [f64; 2],
}

impl Game {
    fn new() -> Result<Self> {
        let mut bodies = RigidBodies::new(0.3, 1.7);
        bodies.add_terrain(&Terrain {
            heights: &[0.0; 41 * 41],
            columns: 41,
            origin: vec3(-20.0, 0.0, -20.0),
            spacing: 1.0,
        });
        let missing = || Error::new("soft.shape", "a shape could not be made");
        let corners = (0..8).map(|index| {
            let side = |bit: usize| if index >> bit & 1 == 0 { -1.0 } else { 1.0 };
            vec3(side(0), side(1), side(2)) * CRATE
        });
        let crate_shape = Shape::hull(corners).ok_or_else(missing)?;
        let body = |position, mass| BodyDesc {
            rotation: Quat::IDENTITY,
            position,
            mass,
            friction: 0.7,
            bounce: 0.1,
            drag: 0.1,
            buoyancy: 0.0,
        };
        bodies.add(&crate_shape, body(lid(), 25.0));
        let shot = Shape::ball(Vec3::ZERO, SHOT);
        for index in 0..SHOTS {
            let place = vec3(index as f32 * 0.5 - 1.0, SHOT, 14.0);
            bodies.add(&shot, body(place, 14.0));
        }
        let things = things();
        for thing in &things {
            let points: Vec<_> = thing
                .mesh
                .vertices
                .iter()
                .map(|vertex| Vec3::from_array(vertex.position))
                .collect();
            let triangles = thing.mesh.indices.as_chunks::<3>().0;
            bodies
                .add_soft(&points, triangles, &thing.desc)
                .ok_or_else(missing)?;
        }
        for side in [-1.0, 1.0] {
            for step in 0..15 {
                let up = step as f32 * 0.1 - PANEL.y;
                bodies.hold_soft(SOFTS - 1, PANEL_AT + vec3(side * PANEL.x, up, 0.0), 0.06, None);
            }
        }
        bodies.release(0, Vec3::ZERO, Vec3::ZERO);
        Ok(Self {
            shown: None,
            bodies,
            things,
            fired: 0,
            view: [0.15, -0.16],
            last: Instant::now(),
            drawn: 0,
            physics: [0.0; 2],
        })
    }

    fn fire(&mut self) {
        let from = PANEL_AT + vec3(0.25, 0.1, 3.5);
        let shot = 1 + self.fired % SHOTS;
        self.bodies.put(shot, Quat::IDENTITY, from);
        self.bodies.release(shot, vec3(-0.8, 1.2, -13.0), Vec3::ZERO);
        self.fired += 1;
    }

    fn play(&mut self, shown: &mut Shown, window: Option<&Window>, input: &Input, delta: f32) -> Result<()> {
        if input.pressed(Key::Up) {
            self.fire();
        }
        let start = Instant::now();
        let renderer = &mut shown.renderer;
        self.bodies.advance(delta, None, |body, place| {
            if body < LOOSE {
                renderer.guide(body, Some(place));
            }
        });
        let spent = start.elapsed().as_secs_f64() * 1e3;
        self.physics = [self.physics[0] + spent, self.physics[1].max(spent)];
        for (index, thing) in self.things.iter().enumerate() {
            if !self.bodies.soft_moves(index) {
                continue;
            }
            let Some(vertices) = renderer.pose(index, 0) else {
                continue;
            };
            let normals = self.bodies.soft_normals(index, thing.normals.iter().copied());
            let places = self.bodies.soft_points(index).zip(normals);
            for (vertex, (place, normal)) in vertices.iter_mut().zip(places) {
                vertex.position = place.to_array();
                vertex.normal = encode_normal(normal.to_array());
            }
        }
        self.view[0] -= input.look[0] * 0.003;
        self.view[1] = (self.view[1] - input.look[1] * 0.003).clamp(-1.2, 0.05);
        let turn = Quat::from_rotation_y(self.view[0]) * Quat::from_rotation_x(self.view[1]);
        let middle = vec3(0.0, 0.8, 0.0);
        let mut eye = middle + turn * (Vec3::Z * 6.2);
        eye.y = eye.y.max(0.2);
        if window.is_some() {
            shown.lines(&["Space throws an iron ball at the panel   mouse looks around   Esc quit"]);
        }
        let environment = Environment {
            hour: 10.5,
            cloud_cover: 0.3,
            ..Environment::default()
        };
        let look = facing((middle - eye).normalize(), Vec3::Y);
        shown.draw(window, (eye, look), &environment, delta)
    }
}

impl Host for Game {
    fn start(&mut self, window: &Window) -> Result<()> {
        self.shown = Some(Shown::new(Some(window), "soft", &scene(&self.things))?);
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
        self.shown = Some(shown);
        Ok(if done { Flow::Exit } else { Flow::Continue })
    }
}

fn check() -> Result<()> {
    let mut game = Game::new()?;
    let mut shown = Shown::new(None, "soft", &scene(&game.things))?;
    let mut input = Input::default();
    let frames = 420;
    for frame in 0..frames {
        input.set(Key::Up, [100, 160, 220].contains(&frame));
        game.play(&mut shown, None, &input, DELTA)?;
        input.end_frame();
        if [8, 30, 60, 122, 180, 400].contains(&frame) {
            shown.save(&format!("soft-{frame:03}"))?;
        }
    }
    println!(
        "physics {:.2} ms on average, {:.2} ms at most",
        game.physics[0] / f64::from(frames),
        game.physics[1]
    );
    for index in 0..SOFTS {
        println!("volume {index}: {:.3}", game.bodies.soft_volume(index));
    }
    shown.finish()
}

fn main() -> Result<()> {
    if asked("--check") {
        return check();
    }
    let config = WindowConfig {
        title: "Thrust soft bodies".into(),
        width: 1600,
        height: 900,
    };
    thrust_platform::run(config, &mut Game::new()?)
}
