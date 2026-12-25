#[path = "support/shown.rs"]
mod shown;
mod support;

use shown::{Shown, asked, facing, number};
use std::time::Instant;
use support::{ball, block, colored, floor, place, single};
use thrust_asset::{Mesh, encode_normal};
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_physics::{BodyDesc, RigidBodies, Shape, Skin, SkinDesc, WaterDesc};
use thrust_platform::{Flow, Host, Input, Key, Window, WindowConfig};
use thrust_render::{
    Environment, Instance, Material, MaterialFlags, Motion, SceneDesc, SceneMesh, Visibility,
};

const DELTA: f32 = 1.0 / 60.0;
const DROPS: usize = 6000;
const QUADS: usize = 16000;
const SPACING: f32 = 0.045;
const THIN: f32 = 0.012;
const TABLE: f32 = 0.5;
const INNER: Vec3 = vec3(0.5, 0.35, 0.3);
const TOYS: usize = 3;
const TOY: f32 = 0.11;
const CUBE: Vec3 = vec3(0.2, 1.4, 0.0);
const TAP: Vec3 = vec3(-0.25, 1.75, 0.0);

struct Wall {
    middle: Vec3,
    half: Vec3,
}

fn walls() -> [Wall; 5] {
    let up = TABLE + 2.0 * THIN + INNER.y;
    let long = vec3(INNER.x + 2.0 * THIN, INNER.y, THIN);
    let short = vec3(THIN, INNER.y, INNER.z);
    let wall = |middle, half| Wall { middle, half };
    [
        wall(
            vec3(0.0, TABLE + THIN, 0.0),
            vec3(long.x, THIN, INNER.z + 2.0 * THIN),
        ),
        wall(vec3(0.0, up, INNER.z + THIN), long),
        wall(vec3(0.0, up, -INNER.z - THIN), long),
        wall(vec3(INNER.x + THIN, up, 0.0), short),
        wall(vec3(-INNER.x - THIN, up, 0.0), short),
    ]
}

fn sheet() -> Mesh {
    let mut mesh = Mesh::default();
    for _ in 0..QUADS {
        mesh.quad([[0.0; 3]; 4], [[0.0; 2]; 4], [0.0, 1.0, 0.0]);
    }
    mesh
}

fn scene() -> SceneDesc {
    let still = |mesh, position, visibility, motion| Instance {
        mesh,
        transform: Affine3A::from_translation(position),
        visibility,
        motion,
    };
    let mut toy = ball(28, 0.0);
    for vertex in &mut toy.vertices {
        vertex.position = vertex.position.map(|side| side * TOY);
    }
    let mut meshes = vec![
        SceneMesh {
            flexible: true,
            ..single(0, sheet())
        },
        single(2, toy.clone()),
        single(3, block(Vec3::splat(TOY))),
        single(4, toy),
        floor(5, 30.0),
        single(6, block(vec3(0.75, TABLE * 0.5, 0.5))),
        single(7, block(vec3(0.05, 0.12, 0.05))),
    ];
    let mut instances: Vec<Instance> = (0..TOYS)
        .map(|toy| still(1 + toy, Vec3::ZERO, Visibility::Solid, Motion::Guided))
        .collect();
    instances.push(still(0, Vec3::ZERO, Visibility::Shadowless, Motion::Still));
    instances.push(place(4, Vec3::ZERO));
    instances.push(place(5, Vec3::Y * TABLE * 0.5));
    instances.push(place(6, TAP + Vec3::Y * 0.13));
    for wall in walls().iter().skip(1) {
        instances.push(still(
            meshes.len(),
            wall.middle,
            Visibility::Shadowless,
            Motion::Still,
        ));
        meshes.push(single(1, block(wall.half)));
    }
    let clear = |color, ior| Material {
        ior,
        flags: MaterialFlags::GLASS,
        ..colored(color, 0.0)
    };
    SceneDesc {
        materials: vec![
            clear([0.72, 0.9, 0.95], 1.33),
            clear([0.96, 0.98, 0.97], 1.0),
            colored([0.8, 0.16, 0.1], 0.4),
            colored([0.62, 0.42, 0.2], 0.7),
            Material {
                metal: 1.0,
                ..colored([0.7, 0.7, 0.72], 0.25)
            },
            colored([0.42, 0.42, 0.41], 0.8),
            colored([0.3, 0.24, 0.2], 0.6),
            colored([0.12, 0.12, 0.13], 0.35),
        ],
        meshes,
        instances,
        ..SceneDesc::default()
    }
}

struct Game {
    shown: Option<Shown>,
    bodies: RigidBodies,
    water: usize,
    skin: Skin,
    open: bool,
    afloat: bool,
    view: [f32; 2],
    last: Instant,
    drawn: u32,
    spent: [f64; 3],
}

impl Game {
    fn new() -> Result<Self> {
        let missing = || Error::new("water.shape", "a shape could not be made");
        let mut bodies = RigidBodies::new(0.3, 1.7);
        bodies.add_wall(Vec3::Y * -0.5, vec3(30.0, 0.5, 30.0), 0.0);
        bodies.add_wall(Vec3::Y * TABLE * 0.5, vec3(0.75, TABLE * 0.5, 0.5), 0.0);
        for wall in walls() {
            bodies.add_wall(wall.middle, wall.half, 0.0);
        }
        let corners = (0..8).map(|index| {
            let side = |bit: usize| if index >> bit & 1 == 0 { -TOY } else { TOY };
            vec3(side(0), side(1), side(2))
        });
        let round = Shape::ball(Vec3::ZERO, TOY);
        let cube = Shape::hull(corners).ok_or_else(missing)?;
        let sphere = 4.0 / 3.0 * std::f32::consts::PI * TOY.powi(3);
        let toys = [
            (&round, sphere * 250.0, 0.0),
            (&cube, (2.0 * TOY).powi(3) * 550.0, 1.0),
            (&round, sphere * 5000.0, 0.3),
        ];
        for (shape, mass, x) in toys {
            let body = bodies.add(
                shape,
                BodyDesc {
                    rotation: Quat::from_rotation_y(0.4),
                    position: vec3(
                        x,
                        if x == 1.0 { TOY } else { TABLE + 0.16 },
                        if x == 0.3 { -0.14 } else { 0.12 },
                    ),
                    mass,
                    friction: 0.5,
                    bounce: 0.1,
                    drag: 0.2,
                    buoyancy: 0.0,
                },
            );
            bodies.release(body, Vec3::ZERO, Vec3::ZERO);
        }
        let water = bodies.add_water(&WaterDesc {
            spacing: SPACING,
            most: DROPS,
            ..WaterDesc::default()
        });
        let skin = Skin::new(&SkinDesc {
            low: vec3(-1.3, -0.05, -1.1),
            high: vec3(1.3, 1.9, 1.1),
            cell: 0.032,
            spacing: SPACING,
            quads: QUADS,
        });
        Ok(Self {
            shown: None,
            bodies,
            water,
            skin: skin.ok_or_else(missing)?,
            open: true,
            afloat: false,
            view: [0.35, -0.24],
            last: Instant::now(),
            drawn: 0,
            spent: [0.0; 3],
        })
    }

    fn play(&mut self, shown: &mut Shown, window: Option<&Window>, input: &Input, delta: f32) -> Result<()> {
        self.open ^= input.pressed(Key::Up);
        let start = Instant::now();
        if self.open {
            self.bodies
                .pour(self.water, [TAP, Vec3::Y * -1.2], 0.07, delta.min(0.05));
        }
        if !self.afloat && self.bodies.water_drops(self.water).len() > 1100 {
            self.afloat = true;
            self.bodies.put(1, Quat::from_rotation_y(0.4), CUBE);
            self.bodies.release(1, Vec3::ZERO, Vec3::ZERO);
        }
        let renderer = &mut shown.renderer;
        self.bodies
            .advance(delta, None, |body, place| renderer.guide(body, Some(place)));
        self.bodies.drain(self.water, |drop| drop.x.hypot(drop.z) > 1.25);
        let stepped = start.elapsed().as_secs_f64() * 1e3;
        if self.bodies.water_moves(self.water) {
            self.skin.wrap(self.bodies.water_drops(self.water));
            if let Some(vertices) = renderer.reshape(0, 0) {
                let (chunks, _) = vertices.as_chunks_mut::<4>();
                let mut quads = self.skin.quads();
                for chunk in chunks {
                    let quad = quads.next().unwrap_or([[Vec3::ZERO, Vec3::Y]; 4]);
                    for (vertex, [place, normal]) in chunk.iter_mut().zip(quad) {
                        vertex.position = place.to_array();
                        vertex.normal = encode_normal(normal.to_array());
                    }
                }
            }
        }
        let whole = start.elapsed().as_secs_f64() * 1e3;
        self.spent = [
            self.spent[0] + stepped,
            self.spent[1] + whole,
            self.spent[2].max(whole),
        ];
        self.view[0] -= input.look[0] * 0.003;
        self.view[1] = (self.view[1] - input.look[1] * 0.003).clamp(-1.2, 0.05);
        let turn = Quat::from_rotation_y(self.view[0]) * Quat::from_rotation_x(self.view[1]);
        let middle = vec3(0.0, 0.85, 0.0);
        let mut eye = middle + turn * (Vec3::Z * 2.6);
        eye.y = eye.y.max(0.2);
        if window.is_some() {
            shown.lines(&["Space opens and closes the tap   mouse looks around   Esc quit"]);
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
        self.shown = Some(Shown::new(Some(window), "water", &scene())?);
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
    let mut shown = Shown::new(None, "water", &scene())?;
    let mut input = Input::default();
    let frames = 960;
    for frame in 0..frames {
        input.set(Key::Up, frame == 760);
        game.play(&mut shown, None, &input, DELTA)?;
        input.end_frame();
        if [40, 200, 420, 640, 750, 959].contains(&frame) {
            shown.save(&format!("water-{frame:03}"))?;
        }
    }
    println!(
        "{} drops, physics {:.2} ms, with the skin {:.2} ms on average, {:.2} ms at most",
        game.bodies.water_drops(game.water).len(),
        game.spent[0] / f64::from(frames),
        game.spent[1] / f64::from(frames),
        game.spent[2]
    );
    shown.finish()
}

fn main() -> Result<()> {
    if asked("--check") {
        return check();
    }
    let config = WindowConfig {
        title: "Thrust water".into(),
        width: 1600,
        height: 900,
    };
    thrust_platform::run(config, &mut Game::new()?)
}
