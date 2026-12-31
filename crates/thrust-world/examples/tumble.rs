use std::path::PathBuf;
use std::sync::Arc;
use thrust_app::{App, Game, Moment, Next, Show, Step, Steps};
use thrust_asset::{AssetStore, Mesh, save_png};
use thrust_core::math::{Quat, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_ecs::{Entity, World};
use thrust_gl::{MaterialId, MeshId, Quality, RendererConfig};
use thrust_gpu::{BufferKind, Gpu, GpuConfig};
use thrust_physics::{BodyDesc, RigidBodies, Shape, Terrain};
use thrust_platform::{Flow, GlConfig, GlContext, GlFlavor, Input, Window, WindowConfig};
use thrust_scene::{Environment, Lamp, Material, SceneDesc, SceneHost, SceneMesh, SceneRoom};
use thrust_world::{Camera, Light, Mirror, Model, Pose};

const SIZE: [u32; 2] = [1280, 720];
const RATE: f32 = 60.0;
const BOXES: usize = 40;
const CHECKED_STEPS: u64 = 400;
const SETTLING: u32 = 40;
const COLORS: [[f32; 3]; 4] = [[0.4; 3], [0.7, 0.05, 0.04], [0.05, 0.25, 0.7], [0.8, 0.5, 0.05]];

struct Tumble {
    world: World,
    bodies: RigidBodies,
    boxes: Vec<Entity>,
    shape: Shape,
    carousel: Entity,
}

impl Tumble {
    fn new() -> Result<Self> {
        let mut world = World::default();
        let mut bodies = RigidBodies::new(0.3, 1.7);
        bodies.add_terrain(&Terrain {
            heights: &[0.0; 41 * 41],
            columns: 41,
            origin: vec3(-20.0, 0.0, -20.0),
            spacing: 1.0,
        });
        world.spawn((Pose::default(), Model::new(MeshId(0))))?;
        let camera = Pose {
            rotation: Quat::from_rotation_x(-0.3),
            ..Pose::at(vec3(0.0, 4.5, 9.0))
        };
        world.spawn((camera, Camera::default()))?;
        let carousel = world.spawn((Pose::at(Vec3::Y * 3.0),))?;
        let lamp = Lamp {
            color: vec3(30.0, 22.0, 12.0),
            ..Lamp::default()
        };
        let light = world.spawn((Pose::at(Vec3::X * 3.0), Light(lamp)))?;
        world.set_parent(light, Some(carousel))?;
        let side = |index: usize, bit: usize| if index & bit == 0 { -0.4 } else { 0.4 };
        let corners = (0..8).map(|index| vec3(side(index, 1), side(index, 2), side(index, 4)));
        Ok(Self {
            world,
            bodies,
            boxes: Vec::with_capacity(BOXES),
            shape: Shape::hull(corners).ok_or_else(|| Error::new("tumble.shape", "a box has no body"))?,
            carousel,
        })
    }

    fn drop_box(&mut self) -> Result<()> {
        let index = self.boxes.len();
        let turn = index as f32 * 2.4;
        let position = vec3(turn.cos() * 0.9, 6.0, turn.sin() * 0.9);
        let rotation = Quat::from_rotation_z(turn);
        self.bodies.add(
            &self.shape,
            BodyDesc {
                rotation,
                position,
                mass: 5.0,
                friction: 0.6,
                bounce: 0.2,
                drag: 0.0,
                buoyancy: 0.0,
            },
        );
        let pose = Pose {
            rotation,
            ..Pose::at(position)
        };
        let model = Model::new(MeshId(1 + index % (COLORS.len() - 1)));
        self.boxes.push(self.world.spawn((pose, model))?);
        Ok(())
    }
}

impl Game for Tumble {
    type Command = ();

    fn step(&mut self, step: Step, _: &()) -> Result<Next> {
        if step.number.is_multiple_of(10) && self.boxes.len() < BOXES {
            self.drop_box()?;
        }
        let (world, boxes) = (&mut self.world, &self.boxes);
        self.bodies.advance(step.seconds, None, |body, transform| {
            if let Some(mut pose) = boxes.get(body).and_then(|entity| world.get_mut::<Pose>(*entity)) {
                *pose = Pose::of(&transform);
            }
        });
        if let Some(mut pose) = self.world.get_mut::<Pose>(self.carousel) {
            pose.rotation = Quat::from_rotation_y(step.number as f32 * step.seconds);
        }
        Ok(Next::Go)
    }
}

fn cuboid(half: Vec3, material: usize) -> SceneMesh {
    let mut mesh = Mesh::default();
    for axis in 0..3 {
        for sign in [-1.0, 1.0] {
            let mut normal = Vec3::ZERO;
            normal[axis] = sign;
            let right = if axis == 1 { Vec3::X } else { Vec3::Y.cross(normal) };
            let up = normal.cross(right);
            let corner = |x: f32, y: f32| ((normal + right * x + up * y) * half).to_array();
            mesh.quad(
                [
                    corner(-1.0, -1.0),
                    corner(1.0, -1.0),
                    corner(1.0, 1.0),
                    corner(-1.0, 1.0),
                ],
                [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
                normal.to_array(),
            );
        }
    }
    SceneMesh {
        parts: vec![(MaterialId(material), mesh)],
        flexible: false,
    }
}

fn furnish(host: &mut dyn SceneHost, store: &Arc<AssetStore>) -> Result<()> {
    let materials = COLORS.map(|color| Material {
        color,
        ..Material::default()
    });
    let mut meshes = vec![cuboid(vec3(20.0, 0.01, 20.0), 0)];
    meshes.extend((1..COLORS.len()).map(|material| cuboid(Vec3::splat(0.4), material)));
    let desc = SceneDesc {
        materials: materials.into(),
        meshes,
        room: SceneRoom {
            instances: BOXES + 1,
            lamps: 1,
            ..SceneRoom::default()
        },
        ..SceneDesc::default()
    };
    host.load_scene(&desc, store).map(|_| ())
}

fn folder() -> Result<PathBuf> {
    let folder = PathBuf::from(".cache/tumble");
    std::fs::create_dir_all(&folder).map_err(Error::wrap("tumble.folder", "create"))?;
    Ok(folder)
}

fn store() -> Result<Arc<AssetStore>> {
    let folder = folder()?;
    Ok(Arc::new(AssetStore::folder(&folder, &folder)))
}

fn drawer(context: GlContext, output: [u32; 2]) -> Result<thrust_gl::Renderer> {
    let config = RendererConfig {
        output,
        quality: Quality::desktop(),
        coding: None,
    };
    thrust_gl::Renderer::new(context, &config)
}

#[derive(Default)]
struct Screen {
    renderer: Option<thrust_gl::Renderer>,
    mirror: Option<Mirror>,
    time: f32,
    frames: Option<u32>,
}

impl Show<Tumble> for Screen {
    fn start(&mut self, game: &mut Tumble, window: &Window) -> Result<()> {
        let config = GlConfig {
            flavor: GlFlavor::Desktop,
            debug: false,
            vertical_sync: true,
        };
        let mut renderer = drawer(GlContext::for_window(window, config)?, window.size())?;
        furnish(&mut renderer, &store()?)?;
        let mut mirror = Mirror::new(&mut game.world)?;
        mirror.follow(&mut game.world)?;
        (self.renderer, self.mirror) = (Some(renderer), Some(mirror));
        Ok(())
    }

    fn listen(&mut self, _: &Input, _: f32, _: &mut ()) {}

    fn stepped(&mut self, game: &mut Tumble) -> Result<()> {
        match &mut self.mirror {
            Some(mirror) => mirror.follow(&mut game.world),
            None => Ok(()),
        }
    }

    fn draw(&mut self, _: &Tumble, moment: &Moment<'_>) -> Result<Flow> {
        let (Some(renderer), Some(mirror)) = (&mut self.renderer, &mut self.mirror) else {
            return Ok(Flow::Exit);
        };
        self.time += moment.delta;
        renderer.resize(moment.window.size())?;
        mirror.show(renderer, moment.part)?;
        if let Some(view) = mirror.view(moment.part, self.time, moment.delta) {
            renderer.render(&view, &Environment::default())?;
            renderer.present()?;
        }
        if let Some(left) = &mut self.frames {
            *left = left.saturating_sub(1);
            if *left == 0 {
                println!("window: {} steps, {} models", moment.steps, mirror.models.len());
                return Ok(Flow::Exit);
            }
        }
        Ok(Flow::Continue)
    }
}

fn no_camera() -> Error {
    Error::new("tumble.camera", "the world has no camera")
}

fn drawn(mirror: &mut Mirror) -> Result<Vec<u8>> {
    let context = GlContext::offscreen(GlConfig {
        flavor: GlFlavor::Desktop,
        debug: true,
        vertical_sync: false,
    })?;
    let mut renderer = drawer(context, SIZE)?;
    furnish(&mut renderer, &store()?)?;
    mirror.forget();
    mirror.show(&mut renderer, 1.0)?;
    for frame in 0..SETTLING {
        let view = mirror.view(1.0, frame as f32 / RATE, 1.0 / RATE);
        renderer.render(&view.ok_or_else(no_camera)?, &Environment::default())?;
    }
    let problems = renderer.problems()?;
    if problems > 0 {
        return Err(Error::new("tumble.problems", "OpenGL reported problems"));
    }
    renderer.read_picture()
}

fn traced(mirror: &mut Mirror) -> Result<Vec<u8>> {
    let validation = std::env::args().any(|word| word == "--validation");
    let mut gpu = Gpu::new(GpuConfig { validation }, None::<&Window>)?;
    let config = thrust_render::RendererConfig {
        output: SIZE,
        target_milliseconds: 100.0,
        fixed_scale: Some(1.0),
    };
    let store = store()?;
    let mut renderer = thrust_render::Renderer::new(&mut gpu, &config, &store)?;
    furnish(&mut renderer.host(&mut gpu), &store)?;
    mirror.forget();
    mirror.show(&mut renderer.host(&mut gpu), 1.0)?;
    let bytes = SIZE.iter().product::<u32>() as usize * 4;
    let readback = gpu.create_buffer(bytes as u64, BufferKind::Readback)?;
    for frame in 0..SETTLING {
        let view = mirror.view(1.0, frame as f32 / RATE, 1.0 / RATE);
        let view = view.ok_or_else(no_camera)?;
        let mut commands = renderer.render(&mut gpu, &view, &Environment::default())?;
        if frame + 1 == SETTLING {
            commands.copy_to_buffer(renderer.screen(), readback)?;
        }
        commands.submit()?;
    }
    if gpu.validation_messages() > 0 {
        return Err(Error::new("tumble.validation", "Vulkan reported problems"));
    }
    gpu.read(readback, bytes)
}

fn colored(pixels: &[u8]) -> Vec<bool> {
    let vivid = |pixel: &[u8; 4]| {
        let [red, green, blue, _] = pixel.map(i32::from);
        (red - blue).abs().max((red - green).abs()) > 70
    };
    pixels.as_chunks::<4>().0.iter().map(vivid).collect()
}

fn check() -> Result<()> {
    let mut app = App::new(Tumble::new()?, Steps::new(RATE)?);
    let mut mirror = Mirror::new(&mut app.game.world)?;
    for _ in 0..CHECKED_STEPS {
        app.play(1, |_, _| {})?;
        mirror.follow(&mut app.game.world)?;
    }
    let pictures = [("drawn", drawn(&mut mirror)?), ("traced", traced(&mut mirror)?)];
    for (name, pixels) in &pictures {
        save_png(&folder()?.join(format!("{name}.png")), SIZE, pixels)?;
    }
    let [left, right] = pictures.map(|(_, pixels)| colored(&pixels));
    let count =
        |both: fn(bool, bool) -> bool| left.iter().zip(&right).filter(|(a, b)| both(**a, **b)).count();
    let (common, any) = (count(|a, b| a && b), count(|a, b| a || b));
    println!(
        "{} models, boxes on {any} pixels, the same in both on {common}",
        mirror.models.len()
    );
    if any < 10_000 || common * 10 < any * 7 {
        return Err(Error::new(
            "tumble.pictures",
            "the renderers show different worlds",
        ));
    }
    Ok(())
}

fn main() -> Result<()> {
    let mut words = std::env::args().skip(1);
    let first = words.next();
    if first.as_deref() == Some("--check") {
        return check();
    }
    let config = WindowConfig {
        title: "Tumble".into(),
        width: SIZE[0],
        height: SIZE[1],
    };
    let mut screen = Screen {
        frames: first.and_then(|count| count.parse().ok()),
        ..Screen::default()
    };
    thrust_app::run(
        config,
        &mut App::new(Tumble::new()?, Steps::new(RATE)?),
        &mut screen,
    )
}
