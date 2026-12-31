mod support;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use support::{Timing, colored, difference, floor};
use thrust_asset::{AssetStore, Mesh, Vertex, encode_normal, save_png};
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_gpu::{BufferId, BufferKind, Gpu, GpuConfig};
use thrust_render::{
    Environment, Instance, InstanceId, MaterialId, MeshId, Motion, Renderer, RendererConfig, SceneDesc,
    SceneMesh, Settings, Upscaler, View, Visibility,
};

const SIZE: [u32; 2] = [1920, 1080];
const FRAMES: u32 = 120;
const WARM: u32 = 40;
const CROP: usize = 320;
const PLACES: [[usize; 2]; 2] = [[430, 380], [1120, 520]];
const PASSES: [&str; 6] = ["dilate", "upscale", "dlss_inputs", "dlss", "fsr", "xess"];
const MODES: [(&str, Upscaler, f32); 11] = [
    ("native", Upscaler::BuiltIn, 1.0),
    ("builtin67", Upscaler::BuiltIn, 0.667),
    ("dlss_quality", Upscaler::DlssQuality, 1.0),
    ("fsr_quality", Upscaler::FsrQuality, 1.0),
    ("xess_quality", Upscaler::XessQuality, 1.0),
    ("dlss_performance", Upscaler::DlssPerformance, 1.0),
    ("fsr_performance", Upscaler::FsrPerformance, 1.0),
    ("xess_performance", Upscaler::XessPerformance, 1.0),
    ("dlss_native", Upscaler::DlssNative, 1.0),
    ("fsr_native", Upscaler::FsrNative, 1.0),
    ("xess_native", Upscaler::XessNative, 1.0),
];

struct Lab {
    gpu: Gpu,
    renderer: Renderer,
    readback: BufferId,
    folder: PathBuf,
    movers: Vec<usize>,
}

fn sphere(material: usize) -> SceneMesh {
    let (rows, columns) = (32u32, 64u32);
    let mut mesh = Mesh::default();
    for row in 0..=rows {
        for column in 0..=columns {
            let down = row as f32 / rows as f32 * std::f32::consts::PI;
            let turn = column as f32 / columns as f32 * std::f32::consts::TAU;
            let normal = vec3(down.sin() * turn.cos(), down.cos(), down.sin() * turn.sin());
            mesh.vertices.push(Vertex {
                position: normal.to_array(),
                normal: encode_normal(normal.to_array()),
                uv: [column as f32 / columns as f32, row as f32 / rows as f32],
            });
        }
    }
    for row in 0..rows {
        for column in 0..columns {
            let a = row * (columns + 1) + column;
            let b = a + columns + 1;
            mesh.indices.extend([a, a + 1, b, b, a + 1, b + 1]);
        }
    }
    whole(material, mesh)
}

fn block(material: usize) -> SceneMesh {
    let mut mesh = Mesh::default();
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        for side in [-1.0, 1.0] {
            let normal = axis * side;
            let u = vec3(axis.y, axis.z, axis.x);
            let v = normal.cross(u);
            let corner = |a: f32, b: f32| ((normal + u * a + v * b) * 0.5).to_array();
            mesh.quad(
                [
                    corner(-1.0, -1.0),
                    corner(1.0, -1.0),
                    corner(1.0, 1.0),
                    corner(-1.0, 1.0),
                ],
                [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                normal.to_array(),
            );
        }
    }
    whole(material, mesh)
}

fn whole(material: usize, mesh: Mesh) -> SceneMesh {
    SceneMesh {
        parts: vec![(MaterialId(material), mesh)],
        flexible: false,
    }
}

fn put(mesh: usize, scale: Vec3, turn: Quat, position: Vec3, motion: Motion) -> Instance {
    Instance {
        mesh: MeshId(mesh),
        transform: Affine3A::from_scale_rotation_translation(scale, turn, position),
        visibility: Visibility::Solid,
        motion,
    }
}

fn mover(index: usize, time: f32) -> Affine3A {
    let phase = index as f32 * 1.3;
    let position = vec3(
        -2.0 + index as f32 * 2.0 + 0.8 * (time * 2.0 + phase).sin(),
        0.9,
        1.0,
    );
    let turn = Quat::from_rotation_y(time * 1.5 + phase);
    Affine3A::from_scale_rotation_translation(vec3(0.5, 0.9, 0.08), turn, position)
}

fn yard() -> (SceneDesc, Vec<usize>) {
    let mut instances = vec![put(0, Vec3::ONE, Quat::IDENTITY, Vec3::ZERO, Motion::Still)];
    for index in 0..900 {
        let (x, z) = ((index % 30) as f32 - 15.0, (index / 30) as f32 - 24.0);
        if (index % 30 + index / 30) % 2 == 0 {
            instances.push(put(
                1,
                vec3(1.0, 0.02, 1.0),
                Quat::IDENTITY,
                vec3(x, 0.01, z),
                Motion::Still,
            ));
        }
    }
    for index in 0..120 {
        let x = index as f32 * 0.16 - 9.6;
        instances.push(put(
            2,
            vec3(0.05, 1.3, 0.03),
            Quat::IDENTITY,
            vec3(x, 0.65, -3.0),
            Motion::Still,
        ));
    }
    for index in 0..14 {
        let turn = Quat::from_rotation_z(0.04 * (index as f32 - 7.0));
        let height = 1.6 + index as f32 * 0.16;
        instances.push(put(
            3,
            vec3(24.0, 0.012, 0.012),
            turn,
            vec3(0.0, height, -5.0),
            Motion::Still,
        ));
    }
    for index in 0..9 {
        let x = index as f32 * 2.0 - 8.0;
        instances.push(put(
            4 + index % 3,
            Vec3::splat(0.6),
            Quat::IDENTITY,
            vec3(x, 0.6, -1.2),
            Motion::Still,
        ));
        instances.push(put(
            1,
            vec3(0.4, 5.0, 0.4),
            Quat::from_rotation_y(0.5),
            vec3(x * 1.4, 2.5, -9.0),
            Motion::Still,
        ));
    }
    let movers = (0..3)
        .map(|index| {
            let mut instance = put(7, Vec3::ONE, Quat::IDENTITY, Vec3::ZERO, Motion::Guided);
            instance.transform = mover(index, 0.0);
            instances.push(instance);
            instances.len() - 1
        })
        .collect();
    let desc = SceneDesc {
        materials: vec![
            colored([0.55, 0.52, 0.47], 0.9),
            colored([0.2, 0.22, 0.25], 0.7),
            colored([0.85, 0.83, 0.78], 0.6),
            colored([0.05; 3], 0.5),
            colored([0.8, 0.2, 0.1], 0.35),
            thrust_render::Material {
                metal: 1.0,
                ..colored([0.9, 0.75, 0.4], 0.12)
            },
            colored([0.1, 0.35, 0.7], 0.5),
            colored([0.15, 0.6, 0.25], 0.5),
        ],
        meshes: vec![
            floor(0, 60.0),
            block(1),
            block(2),
            block(3),
            sphere(4),
            sphere(5),
            sphere(6),
            block(7),
        ],
        instances,
        ..SceneDesc::default()
    };
    (desc, movers)
}

impl Lab {
    fn new() -> Result<Self> {
        let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.cache/upscaling");
        std::fs::create_dir_all(&folder).map_err(Error::wrap("example.cache", folder.display()))?;
        let store = Arc::new(AssetStore::folder(&folder, &folder));
        let validation = std::env::args().any(|argument| argument == "--validation");
        let mut gpu = Gpu::new(GpuConfig { validation }, None::<&thrust_platform::Window>)?;
        let config = RendererConfig {
            output: SIZE,
            target_milliseconds: 100.0,
            fixed_scale: Some(1.0),
        };
        let mut renderer = Renderer::new(&mut gpu, &config, &store)?;
        let (desc, movers) = yard();
        renderer.load_scene(&mut gpu, &desc, &store)?;
        Ok(Self {
            readback: gpu.create_buffer(u64::from(SIZE[0] * SIZE[1] * 16), BufferKind::Readback)?,
            gpu,
            renderer,
            folder,
            movers,
        })
    }

    fn frame(&mut self, time: f32, reset: bool, keep: bool, timing: Option<&mut Timing>) -> Result<()> {
        for (index, instance) in self.movers.iter().enumerate() {
            self.renderer
                .guide(InstanceId(*instance), Some(mover(index, time)));
        }
        let eye = vec3((time * 1.2).sin() * 1.5, 1.7, 6.0);
        let target = vec3((time * 1.2).sin() * 0.4, 1.1, 0.0);
        let view = View {
            eye,
            forward: (target - eye).normalize(),
            vertical_fov: 0.9,
            time,
            delta: 1.0 / 60.0,
            reset,
            debug: 0,
        };
        let environment = Environment {
            hour: 10.0,
            cloud_cover: 0.0,
            rain: 0.0,
            wetness: 0.0,
            wind: 0.0,
            mist: 0.0,
            ..Environment::default()
        };
        let start = Instant::now();
        let mut commands = self.renderer.render(&mut self.gpu, &view, &environment)?;
        if keep {
            commands.copy_to_buffer(self.renderer.screen(), self.readback)?;
        }
        commands.submit()?;
        if let Some(timing) = timing {
            timing.add(start.elapsed().as_secs_f32() * 1000.0, &self.renderer.stats());
        }
        Ok(())
    }

    fn picture(&mut self, moving: bool, timing: &mut Timing) -> Result<Vec<u8>> {
        for frame in 0..FRAMES {
            let time = if moving { frame as f32 } else { FRAMES as f32 - 1.0 } / 60.0;
            let timing = (frame >= WARM).then_some(&mut *timing);
            self.frame(time, frame == 0, frame + 1 == FRAMES, timing)?;
        }
        self.gpu.wait_idle()?;
        let [width, height] = self.renderer.output().map(|side| side as usize);
        self.gpu.read(self.readback, width * height * 4)
    }

    fn reference(&mut self) -> Result<Vec<u8>> {
        let double = SIZE.map(|side| side * 2);
        self.renderer.resize(&mut self.gpu, double)?;
        let large = self.picture(false, &mut Timing::default())?;
        self.renderer.resize(&mut self.gpu, SIZE)?;
        let stride = double[0] as usize * 4;
        let small = (0..SIZE[1] as usize).flat_map(|row| {
            let large = &large;
            (0..SIZE[0] as usize * 4).map(move |byte| {
                let first = row * 2 * stride + byte / 4 * 8 + byte % 4;
                let sum: u32 = [0, 4, stride, stride + 4]
                    .into_iter()
                    .map(|offset| u32::from(large[first + offset]))
                    .sum();
                (sum / 4) as u8
            })
        });
        Ok(small.collect())
    }

    fn save(&self, name: &str, size: [u32; 2], pixels: &[u8]) -> Result<()> {
        save_png(&self.folder.join(format!("{name}.png")), size, pixels)
    }
}

fn settings(upscaler: Upscaler, scale: f32) -> Settings {
    Settings {
        upscaler,
        scale: Some(scale),
        ..Settings::default()
    }
}

fn crop(pixels: &[u8], [left, top]: [usize; 2], sheet: &mut [u8], column: usize, row: usize, columns: usize) {
    let stride = columns * CROP * 4;
    for line in 0..CROP {
        let from = ((top + line) * SIZE[0] as usize + left) * 4;
        let to = (row * CROP + line) * stride + column * CROP * 4;
        sheet[to..to + CROP * 4].copy_from_slice(&pixels[from..from + CROP * 4]);
    }
}

fn main() -> Result<()> {
    let only = std::env::args()
        .skip_while(|argument| argument != "--mode")
        .nth(1);
    let start = Instant::now();
    let mut lab = Lab::new()?;
    println!("start {:.0} ms", start.elapsed().as_secs_f32() * 1000.0);
    for support in Renderer::upscalers(&mut lab.gpu) {
        println!("{support:?}");
    }
    let truth = lab.reference()?;
    lab.save("reference", SIZE, &truth)?;
    let everything = vec![true; truth.len() / 4];
    let modes: Vec<_> = MODES
        .iter()
        .filter(|(name, ..)| only.as_ref().is_none_or(|only| name.contains(only.as_str())))
        .collect();
    let columns = modes.len() + 1;
    let mut sheet = vec![255; columns * CROP * CROP * 4 * 4];
    for (row, place) in PLACES.iter().chain(&PLACES).enumerate() {
        crop(&truth, *place, &mut sheet, 0, row, columns);
    }
    for (index, (name, upscaler, scale)) in modes.into_iter().enumerate() {
        let plain = settings(Upscaler::BuiltIn, *scale);
        lab.renderer.apply(&mut lab.gpu, plain)?;
        lab.frame(0.0, true, false, None)?;
        let before = lab.gpu.used_memory()?;
        let start = Instant::now();
        let wanted = settings(*upscaler, *scale);
        if let Err(error) = lab.renderer.apply(&mut lab.gpu, wanted) {
            println!("{name}: {error}, now {:?}", lab.renderer.settings().upscaler);
            continue;
        }
        let ready = start.elapsed().as_secs_f32() * 1000.0;
        let mut timing = Timing::default();
        let messages = lab.gpu.validation_messages();
        let still = lab.picture(false, &mut timing)?;
        let moving = lab.picture(true, &mut timing)?;
        let after = lab.gpu.used_memory()?;
        let memory = after.zip(before).map_or(0.0, |(after, before)| {
            (after as f64 - before as f64) / f64::from(1 << 20)
        });
        println!(
            "{name}: {:?}, still {:.2}, moving {:.2}, {memory:.0} MB, ready in {ready:.0} ms",
            lab.renderer.stats().internal,
            difference(&still, &truth, &everything),
            difference(&moving, &truth, &everything),
        );
        timing.report(&PASSES);
        let new = lab.gpu.validation_messages() - messages;
        if new > 0 {
            println!("  {new} validation messages");
        }
        lab.save(&format!("{name}_still"), SIZE, &still)?;
        lab.save(&format!("{name}_moving"), SIZE, &moving)?;
        for (row, place) in PLACES.iter().enumerate() {
            crop(&still, *place, &mut sheet, index + 1, row, columns);
            crop(&moving, *place, &mut sheet, index + 1, row + 2, columns);
        }
    }
    let size = [columns * CROP, CROP * 4].map(|side| side as u32);
    lab.save("sheet", size, &sheet)?;
    let messages = lab.gpu.validation_messages();
    println!("validation messages: {messages}");
    if messages > 0 {
        return Err(Error::new("example.validation", "Vulkan reported problems"));
    }
    Ok(())
}
