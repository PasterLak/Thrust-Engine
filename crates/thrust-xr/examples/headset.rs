use std::path::PathBuf;
use std::sync::Arc;
use thrust_asset::{AssetStore, Mesh, save_png};
use thrust_core::math::{Affine3A, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_gpu::{BufferKind, Gpu, GpuConfig, StandIn};
use thrust_render::{
    Environment, Eyes, FrameStats, Instance, Material, Motion, Renderer, RendererConfig, SceneDesc,
    SceneMesh, Visibility,
};
use thrust_xr::{Hand, Head, Headset, Phase, Side, SimulatedHead};

const HANDS: [usize; 2] = [1, 2];
const FRAME_MILLISECONDS: f32 = 10.0;

struct Show {
    renderer: Renderer,
    environment: Environment,
    first: bool,
}

fn block(size: Vec3) -> Mesh {
    let mut mesh = Mesh::default();
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        for side in [-0.5, 0.5] {
            let normal = axis * side;
            let first = vec3(axis.y, axis.z, axis.x) * 0.5;
            let second = (normal * 2.0).cross(first);
            let corner = |u: f32, v: f32| ((normal + first * u + second * v) * size).to_array();
            mesh.quad(
                [
                    corner(-1.0, -1.0),
                    corner(1.0, -1.0),
                    corner(1.0, 1.0),
                    corner(-1.0, 1.0),
                ],
                [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                (normal * 2.0).to_array(),
            );
        }
    }
    mesh
}

fn scene() -> SceneDesc {
    let material = |color, roughness| Material {
        color,
        roughness,
        ..Material::default()
    };
    let mesh = |material, size| SceneMesh {
        parts: vec![(material, block(size))],
        flexible: false,
    };
    let place = |mesh, position, motion| Instance {
        mesh,
        transform: Affine3A::from_translation(position),
        visibility: Visibility::Solid,
        motion,
    };
    let mut instances = vec![place(0, vec3(0.0, -0.05, 0.0), Motion::Still)];
    instances.extend(HANDS.map(|_| place(1, Vec3::ZERO, Motion::Guided)));
    for index in 0..24 {
        let angle = index as f32 / 24.0 * std::f32::consts::TAU;
        let position = vec3(angle.sin() * 4.0, 1.0, -angle.cos() * 4.0);
        instances.push(place(2 + index % 2, position, Motion::Still));
    }
    SceneDesc {
        materials: vec![
            material([0.35, 0.36, 0.38], 0.8),
            material([0.1, 0.5, 0.9], 0.4),
            material([0.8, 0.35, 0.15], 0.5),
            material([0.85, 0.8, 0.7], 0.15),
        ],
        meshes: vec![
            mesh(0, vec3(60.0, 0.1, 60.0)),
            mesh(1, vec3(0.05, 0.05, 0.16)),
            mesh(2, vec3(0.4, 2.0, 0.4)),
            mesh(3, vec3(0.6, 2.0, 0.6)),
        ],
        instances,
        ..SceneDesc::default()
    }
}

impl Show {
    fn new(gpu: &mut Gpu, output: [u32; 2]) -> Result<Self> {
        let folder = folder()?;
        let store = Arc::new(AssetStore::folder(&folder, &folder));
        let config = RendererConfig {
            output,
            target_milliseconds: FRAME_MILLISECONDS,
            fixed_scale: None,
        };
        let pipelines = folder.join("pipelines.bin");
        let begun = std::time::Instant::now();
        gpu.load_pipeline_cache(&pipelines)?;
        let mut renderer = Renderer::new(gpu, &config, &store)?;
        println!("renderer after {:.1} s", begun.elapsed().as_secs_f32());
        gpu.save_pipeline_cache(&pipelines)?;
        renderer.load_scene(gpu, &scene(), &store)?;
        Ok(Self {
            renderer,
            environment: Environment {
                hour: 10.0,
                cloud_cover: 0.2,
                rain: 0.0,
                wetness: 0.0,
                ..Environment::default()
            },
            first: true,
        })
    }

    fn view<'a>(&mut self, head: &'a Head) -> Eyes<'a> {
        for (instance, hand) in HANDS.into_iter().zip(&head.hands) {
            self.renderer.guide(instance, hand.grip.map(placed));
        }
        Eyes {
            eyes: &head.eyes,
            time: head.time,
            delta: head.delta,
            reset: std::mem::take(&mut self.first),
        }
    }
}

fn placed(pose: thrust_core::Pose) -> Affine3A {
    Affine3A::from_rotation_translation(pose.rotation, pose.position)
}

fn folder() -> Result<PathBuf> {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.cache/headset");
    std::fs::create_dir_all(&folder).map_err(Error::wrap("example.cache", folder.display()))?;
    Ok(folder)
}

fn simulate(config: GpuConfig) -> Result<()> {
    let mut head = SimulatedHead::new(90.0);
    let mut runtime = StandIn::new()?;
    let mut gpu = Gpu::hosted(config, &mut runtime)?;
    let size = head.eye_size();
    let layers = runtime.create_layers(&mut gpu, size)?;
    let mut show = Show::new(&mut gpu, size)?;
    let bytes = size[0] as usize * size[1] as usize * 4;
    let buffers = [
        gpu.create_buffer(bytes as u64, BufferKind::Readback)?,
        gpu.create_buffer(bytes as u64, BufferKind::Readback)?,
    ];
    for frame in 0..120 {
        let seen = head.wait();
        let view = show.view(&seen);
        let mut commands = show.renderer.render_eyes(&mut gpu, &view, &show.environment)?;
        for (index, layer) in layers.iter().enumerate() {
            commands.copy_to_layer(show.renderer.eye_screen(index), layer)?;
            if frame == 119 {
                commands.copy_layer_to_buffer(layer, buffers[index])?;
            }
        }
        commands.submit()?;
    }
    let [left, right] = [gpu.read(buffers[0], bytes)?, gpu.read(buffers[1], bytes)?];
    let row = size[0] as usize * 4;
    let mut wide = Vec::with_capacity(bytes * 2);
    for (left, right) in left.chunks(row).zip(right.chunks(row)) {
        wide.extend_from_slice(left);
        wide.extend_from_slice(right);
    }
    let path = folder()?.join("simulated.png");
    save_png(&path, [size[0] * 2, size[1]], &wide)?;
    let stats = show.renderer.stats();
    println!(
        "simulated headset: {}x{} per eye, traced at {:?}, {:.2} ms of GPU time, {}",
        size[0],
        size[1],
        stats.internal,
        stats.gpu_milliseconds,
        path.display()
    );
    runtime.release(&mut gpu)?;
    finish(&gpu)
}

fn wear(headset: Headset, config: GpuConfig) -> Result<()> {
    let size = headset.eye_size();
    println!(
        "{}, {}x{} per eye, leave with both menu or both stick buttons",
        headset.name(),
        size[0],
        size[1]
    );
    let begun = std::time::Instant::now();
    let mut session = headset.start(config)?;
    println!("session after {:.1} s", begun.elapsed().as_secs_f32());
    let mut show = Show::new(session.gpu(), size)?;
    println!("scene after {:.1} s", begun.elapsed().as_secs_f32());
    let mut settings = show.renderer.settings();
    settings.scale = option("--scale");
    settings.foveation = option("--fovea");
    show.renderer.apply(session.gpu(), settings)?;
    if !std::env::args().any(|argument| argument == "--corners") {
        for eye in 0..2 {
            let outline = session.lens_outline(eye)?;
            show.renderer.hide_corners(session.gpu(), eye, &outline)?;
        }
    }
    println!("refresh rates: {:?}", session.rates()?);
    let mut held = [false; 2];
    let mut watch = Watch::new(option("--seconds"));
    let mut last = None;
    loop {
        let phase = session.poll()?;
        if last.replace(phase) != Some(phase) {
            println!("session: {phase:?}");
        }
        if phase == Phase::Ended {
            break;
        }
        let Some(frame) = session.wait()? else {
            if watch.is_lonely() {
                println!("nothing was shown: is the headset worn?");
                break;
            }
            continue;
        };
        let view = show.view(&frame.head);
        let mut commands = show
            .renderer
            .render_eyes(session.gpu(), &view, &show.environment)?;
        for (index, target) in frame.targets.iter().enumerate() {
            commands.copy_to_layer(show.renderer.eye_screen(index), target)?;
        }
        commands.submit()?;
        let hands = frame.head.hands;
        let period = frame.period;
        session.finish(frame)?;
        for (index, side) in [Side::Left, Side::Right].into_iter().enumerate() {
            let pressed = hands[index].trigger > 0.5;
            if pressed && !held[index] {
                session.pulse(side, 0.6, 0.05)?;
            }
            held[index] = pressed;
        }
        if watch.note(&show.renderer.stats(), period) || leaving(&hands) {
            session.leave()?;
        }
    }
    watch.report();
    finish(session.gpu())
}

fn option(name: &str) -> Option<f32> {
    let mut words = std::env::args();
    words.find(|word| word == name)?;
    words.next()?.parse().ok()
}

struct Watch {
    end: Option<f32>,
    start: std::time::Instant,
    frames: u32,
    gpu: f32,
    slowest: f32,
    period: f32,
    internal: [u32; 2],
    passes: Vec<(&'static str, f32)>,
}

impl Watch {
    fn new(end: Option<f32>) -> Self {
        Self {
            end,
            start: std::time::Instant::now(),
            frames: 0,
            gpu: 0.0,
            slowest: 0.0,
            period: 0.0,
            internal: [0; 2],
            passes: Vec::new(),
        }
    }

    fn is_lonely(&self) -> bool {
        self.end.is_some() && self.frames == 0 && self.start.elapsed().as_secs() > 15
    }

    fn note(&mut self, stats: &FrameStats<'_>, period: f32) -> bool {
        self.frames += 1;
        self.period = period;
        self.internal = stats.internal;
        if self.frames == 90 {
            self.start = std::time::Instant::now();
        }
        if self.frames > 90 {
            self.gpu += stats.gpu_milliseconds;
            self.slowest = self.slowest.max(stats.gpu_milliseconds);
            for pass in stats.passes {
                match self.passes.iter_mut().find(|(name, _)| *name == pass.name) {
                    Some((_, sum)) => *sum += pass.milliseconds,
                    None => self.passes.push((pass.name, pass.milliseconds)),
                }
            }
        }
        let spent = self.start.elapsed().as_secs_f32();
        self.frames > 90 && self.end.is_some_and(|end| spent > end)
    }

    fn report(&mut self) {
        let count = self.frames.saturating_sub(90).max(1) as f32;
        println!(
            "{:.1} frames a second of {:.0}, traced at {:?}, GPU {:.2} ms, slowest {:.2} ms",
            count / self.start.elapsed().as_secs_f32(),
            1.0 / self.period.max(1e-3),
            self.internal,
            self.gpu / count,
            self.slowest
        );
        self.passes.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (name, sum) in self.passes.iter().take(16) {
            println!("  {name} {:.2}", sum / count);
        }
    }
}

fn leaving(hands: &[Hand; 2]) -> bool {
    hands.iter().all(|hand| hand.menu) || hands.iter().all(|hand| hand.stick_pressed)
}

fn finish(gpu: &Gpu) -> Result<()> {
    let messages = gpu.validation_messages();
    println!("validation messages: {messages}");
    if messages > 0 {
        return Err(Error::new("example.validation", "Vulkan reported problems"));
    }
    Ok(())
}

fn main() -> Result<()> {
    let wants = |name: &str| std::env::args().any(|argument| argument == name);
    let config = GpuConfig {
        validation: wants("--validation"),
    };
    if wants("--simulate") {
        return simulate(config);
    }
    match Headset::find("ThrustEngine sample") {
        Ok(headset) if wants("--find") => {
            println!("found {}", headset.name());
            Ok(())
        }
        Ok(headset) => wear(headset, config),
        Err(error) => {
            println!("{}: {}", error.code, error.message);
            println!("add --simulate to draw a picture without a headset");
            Ok(())
        }
    }
}
