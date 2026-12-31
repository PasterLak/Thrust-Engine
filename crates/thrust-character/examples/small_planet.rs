use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use thrust_asset::{AssetStore, Mesh, Vertex, encode_normal, save_png};
use thrust_character::{Around, Character, Contact, Ground, Input, Mannequin, Outcome, Settings, WALK};
use thrust_core::math::{Affine3A, Quat, Vec3, vec2, vec3};
use thrust_core::{Error, Result};
use thrust_gl::{
    Environment, Globe, Instance, InstanceId, Material, MaterialId, MeshId, Motion, Quality, Renderer,
    RendererConfig, SceneDesc, SceneHost, SceneMesh, Space, View, Visibility,
};
use thrust_platform::{Flow, GlConfig, GlContext, GlFlavor, Host, Key, Window, WindowConfig};

const SIZE: [u32; 2] = [960, 720];
const DELTA: f32 = 1.0 / 60.0;
const RADIUS: f32 = 9.0;
const RINGS: usize = 96;
const PICTURES: usize = 8;

fn height(up: Vec3) -> f32 {
    let wave = (up.x * 5.0).sin() * (up.y * 4.0 + 1.0).sin() + (up.z * 6.0 + up.x * 2.0).sin() * 0.6;
    RADIUS + wave * 0.22
}

fn normal(up: Vec3) -> Vec3 {
    let side = up.any_orthonormal_vector();
    let other = up.cross(side);
    let point = |way: Vec3| {
        let up = (up + way * 0.01).normalize();
        up * height(up)
    };
    let along = point(side) - point(-side);
    let across = point(other) - point(-other);
    along.cross(across).normalize()
}

fn planet() -> Mesh {
    let mut mesh = Mesh::default();
    let columns = RINGS * 2;
    for ring in 0..=RINGS {
        for column in 0..=columns {
            let (v, u) = (ring as f32 / RINGS as f32, column as f32 / columns as f32);
            let turn = Quat::from_rotation_y(u * std::f32::consts::TAU);
            let up = turn * Quat::from_rotation_z(v * std::f32::consts::PI) * Vec3::Y;
            mesh.vertices.push(Vertex {
                position: (up * height(up)).to_array(),
                normal: encode_normal(normal(up).to_array()),
                uv: [u, v],
            });
        }
    }
    for corner in (0..RINGS).flat_map(|ring| (0..columns).map(move |column| ring * (columns + 1) + column)) {
        let [here, below] = [corner, corner + columns + 1].map(|index| index as u32);
        mesh.indices
            .extend([here, below, here + 1, here + 1, below, below + 1]);
    }
    mesh
}

fn post() -> Mesh {
    let mut mesh = Mesh::default();
    for side in 0..4 {
        let turn = Quat::from_rotation_y(side as f32 * std::f32::consts::FRAC_PI_2);
        let corner = |x: f32, y: f32| (turn * vec3(x * 0.12, y, 0.12)).to_array();
        let corners = [
            corner(-1.0, 0.0),
            corner(1.0, 0.0),
            corner(1.0, 1.4),
            corner(-1.0, 1.4),
        ];
        mesh.quad(corners, [[0.0; 2]; 4], (turn * Vec3::Z).to_array());
    }
    mesh
}

fn scene(mannequin: &Mannequin) -> SceneDesc {
    let plain = |color| Material {
        color,
        roughness: 0.9,
        ..Material::default()
    };
    let part = |material, mesh| SceneMesh {
        parts: vec![(material, mesh)],
        flexible: false,
    };
    let placed = |mesh, transform, motion| Instance {
        mesh,
        transform,
        visibility: Visibility::Solid,
        motion,
    };
    let mut materials = Mannequin::materials().to_vec();
    materials.extend([plain([0.16, 0.24, 0.1]), plain([0.75, 0.38, 0.1])]);
    let mut instances = vec![
        placed(MeshId(0), Affine3A::IDENTITY, Motion::Guided),
        placed(MeshId(1), Affine3A::IDENTITY, Motion::Still),
    ];
    instances.extend((0..60).map(|index| {
        let share = (index as f32 + 0.5) / 60.0;
        let turn = Quat::from_rotation_y(index as f32 * 2.4);
        let up = turn * Quat::from_rotation_z((1.0 - 2.0 * share).acos()) * Vec3::Y;
        let stands = Quat::from_rotation_arc(Vec3::Y, up);
        let place = Affine3A::from_rotation_translation(stands, up * (height(up) - 0.05));
        placed(MeshId(2), place, Motion::Still)
    }));
    SceneDesc {
        meshes: vec![
            mannequin.scene_mesh([0, 1]),
            part(MaterialId(2), planet()),
            part(MaterialId(3), post()),
        ],
        materials,
        instances,
        skins: vec![mannequin.skin(0)],
        ..SceneDesc::default()
    }
}

struct Walk {
    renderer: Renderer,
    character: Character,
    contact: Contact,
    steps: u32,
    jumps: u32,
}

impl Walk {
    fn new(context: GlContext, size: [u32; 2]) -> Result<Self> {
        let config = RendererConfig {
            output: size,
            quality: Quality::default(),
            coding: None,
        };
        let mut renderer = Renderer::new(context, &config)?;
        let mannequin = Mannequin::new();
        let folder = folder()?;
        renderer.load_scene(
            &scene(&mannequin),
            &Arc::new(AssetStore::folder(&folder, &folder)),
        )?;
        let place = thrust_core::world::Place::default();
        let sun = Globe {
            place: place + thrust_core::math::DVec3::new(9.0e10, 7.0e10, 9.0e10),
            radius: 6.96e8,
            glow: Vec3::splat(40.0),
            ..Globe::default()
        };
        renderer.set_space(Some(&Space {
            globes: vec![sun],
            star: 0,
            air: 0.0,
        }))?;
        Ok(Self {
            renderer,
            character: Character::new(&mannequin, Settings::default())?,
            contact: Contact {
                feet: Vec3::Y * height(Vec3::Y),
                grounded: true,
                ..Contact::default()
            },
            steps: 0,
            jumps: 0,
        })
    }

    fn step(&mut self, input: &Input, delta: f32) -> Outcome {
        let (character, contact) = (&mut self.character, &mut self.contact);
        character.stand_along(contact.feet);
        let up = character.up();
        let mut around = Around {
            ground: &mut |place: Vec3| {
                let below = place.normalize();
                Some(Ground {
                    height: (below * height(below)).dot(up),
                    normal: normal(below),
                })
            },
            free_way: &mut |_, to: Vec3| {
                if to.length() > height(to.normalize()) + 0.2 {
                    1.0
                } else {
                    0.4
                }
            },
        };
        let steps = &mut self.steps;
        let outcome = character.step(input, contact, delta, &mut around, |_| *steps += 1);
        self.jumps += u32::from(outcome.jumped);
        contact.velocity = outcome.velocity;
        let next = contact.feet + outcome.velocity * delta;
        let above = next.normalize();
        let floor = height(above);
        let near = if contact.grounded && !outcome.jumped {
            0.2
        } else {
            0.0
        };
        contact.grounded = next.length() <= floor + near && !outcome.jumped;
        contact.feet = above
            * if contact.grounded {
                floor
            } else {
                next.length().max(floor)
            };
        self.renderer.guide(InstanceId(0), Some(character.place()));
        if let Some(actor) = self.renderer.actor(InstanceId(0)) {
            actor.bones.copy_from_slice(character.matrices());
        }
        outcome
    }

    fn draw(&mut self, outcome: &Outcome, time: f32, delta: f32) -> Result<()> {
        self.renderer.roll(outcome.roll);
        let view = View {
            eye: outcome.eye,
            forward: outcome.forward,
            vertical_fov: 1.0,
            time,
            delta,
            reset: false,
            debug: 0,
        };
        self.renderer.render(&view, &Environment::default())
    }
}

struct Game {
    walk: Option<Walk>,
    last: Instant,
    time: f32,
    drawn: u32,
}

impl Host for Game {
    fn start(&mut self, window: &Window) -> Result<()> {
        let config = GlConfig {
            flavor: GlFlavor::Desktop,
            debug: false,
            vertical_sync: true,
        };
        self.walk = Some(Walk::new(GlContext::for_window(window, config)?, window.size())?);
        self.last = Instant::now();
        Ok(())
    }

    fn frame(&mut self, window: &Window, keys: &thrust_platform::Input) -> Result<Flow> {
        let Some(walk) = &mut self.walk else {
            return Ok(Flow::Exit);
        };
        let delta = self.last.elapsed().as_secs_f32().clamp(0.001, 0.05);
        self.last = Instant::now();
        self.time += delta;
        let input = Input {
            walk: vec2(
                keys.axis(Key::Left, Key::Right),
                keys.axis(Key::Back, Key::Forward),
            ),
            look: vec2(-keys.look[0], -keys.look[1]) * 0.0025,
            run: keys.held(Key::Sprint),
            jump: keys.pressed(Key::Up),
        };
        let outcome = walk.step(&input, delta);
        if window.size().contains(&0) {
            return Ok(Flow::Continue);
        }
        walk.renderer.resize(window.size())?;
        walk.draw(&outcome, self.time, delta)?;
        walk.renderer.present()?;
        self.drawn += 1;
        let frames = std::env::args().find_map(|text| text.strip_prefix("--frames=")?.parse().ok());
        Ok(if frames == Some(self.drawn) {
            println!(
                "{} frames drawn, errors {}",
                self.drawn,
                walk.renderer.problems()?
            );
            Flow::Exit
        } else {
            Flow::Continue
        })
    }
}

fn folder() -> Result<PathBuf> {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.cache/small-planet");
    std::fs::create_dir_all(&folder).map_err(Error::wrap("example.cache", folder.display()))?;
    Ok(folder)
}

fn check() -> Result<()> {
    let context = GlContext::offscreen(GlConfig {
        flavor: GlFlavor::Desktop,
        debug: true,
        vertical_sync: false,
    })?;
    let mut walk = Walk::new(context, SIZE)?;
    let frames = (RADIUS * std::f32::consts::TAU / WALK.speed / DELTA) as usize;
    let mut lowest = RADIUS;
    for frame in 0..frames {
        let input = Input {
            walk: vec2(0.0, 1.0),
            jump: frame % 240 == 200,
            ..Input::default()
        };
        let outcome = walk.step(&input, DELTA);
        lowest = lowest.min(walk.contact.feet.y);
        if frame % (frames / PICTURES) != 60 {
            continue;
        }
        (0..3).try_for_each(|_| walk.draw(&outcome, frame as f32 * DELTA, DELTA))?;
        let pixels = walk.renderer.read_picture()?;
        let name = format!("{:02}.png", frame / (frames / PICTURES));
        save_png(&folder()?.join(name), SIZE, &pixels)?;
    }
    let (steps, jumps) = (walk.steps, walk.jumps);
    let problems = walk.renderer.problems()?;
    println!("{steps} footsteps, {jumps} jumps, lowest point {lowest:.2}, errors {problems}");
    if problems > 0 || lowest > -RADIUS * 0.9 || jumps < 3 {
        return Err(Error::new(
            "example.planet",
            "the walk around the planet is wrong",
        ));
    }
    Ok(())
}

fn main() -> Result<()> {
    if std::env::args().any(|argument| argument == "--check") {
        return check();
    }
    let config = WindowConfig {
        title: "Thrust small planet: WASD walk, Shift run, Space jump, click for the mouse, F11 full screen"
            .into(),
        width: 1600,
        height: 900,
    };
    let mut game = Game {
        walk: None,
        last: Instant::now(),
        time: 0.0,
        drawn: 0,
    };
    thrust_platform::run(config, &mut game)
}
