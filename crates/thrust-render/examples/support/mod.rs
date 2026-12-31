#![allow(dead_code)]

pub mod yard;

use std::f32::consts::{PI, TAU};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use thrust_asset::{AssetStore, Mesh, Vertex, encode_normal, save_png};
use thrust_core::math::{Affine3A, Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_gpu::{BufferId, BufferKind, Gpu, GpuConfig};
use thrust_render::{
    Environment, FrameStats, Instance, Material, MaterialFlags, MaterialId, MeshId, Motion, Renderer,
    RendererConfig, SceneDesc, SceneMesh, ScreenEffect, SurfaceShader, View, Visibility,
};

pub const SIZE: [u32; 2] = [1280, 720];
pub const FIELD: f32 = 0.9;

pub struct Stage {
    pub gpu: Gpu,
    pub renderer: Renderer,
    pub environment: Environment,
    pub eye: Vec3,
    pub target: Vec3,
    pub folder: PathBuf,
    store: Arc<AssetStore>,
    readback: BufferId,
    frame: u32,
    pub speed: f32,
    clock: f32,
}

#[derive(Default)]
pub struct Timing {
    pub cpu: Vec<f32>,
    pub passes: Vec<(&'static str, f32)>,
    pub frames: u32,
}

impl Stage {
    pub fn new(name: &str) -> Result<Self> {
        Self::dressed(name, &[])
    }

    pub fn dressed(name: &str, shaders: &[SurfaceShader]) -> Result<Self> {
        let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../.cache")
            .join(name);
        std::fs::create_dir_all(&folder).map_err(Error::wrap("example.cache", folder.display()))?;
        let store = Arc::new(AssetStore::folder(&folder, &folder));
        let validation = std::env::args().any(|argument| argument == "--validation");
        let window = None::<&thrust_platform::Window>;
        let mut gpu = if std::env::args().any(|argument| argument == "meshless") {
            Gpu::without_mesh_shaders(GpuConfig { validation }, window)?
        } else {
            Gpu::new(GpuConfig { validation }, window)?
        };
        let config = RendererConfig {
            output: SIZE,
            target_milliseconds: 100.0,
            fixed_scale: Some(1.0),
        };
        let renderer = Renderer::with_surfaces(&mut gpu, &config, &store, MaterialFlags::ALL, shaders)?;
        gpu.finish_pipelines()?;
        Ok(Self {
            renderer,
            readback: gpu.create_buffer(u64::from(SIZE[0] * SIZE[1] * 4), BufferKind::Readback)?,
            gpu,
            environment: Environment {
                hour: 11.0,
                cloud_cover: 0.1,
                rain: 0.0,
                wetness: 0.0,
                wind: 0.0,
                wind_heading: [1.0, 0.0],
                mist: 0.0,
                ..Environment::default()
            },
            eye: Vec3::new(0.0, 3.0, 8.0),
            target: Vec3::Y,
            folder,
            store,
            frame: 0,
            speed: 1.0,
            clock: 0.0,
        })
    }

    pub fn load(&mut self, desc: &SceneDesc) -> Result<()> {
        self.frame = 0;
        self.clock = 0.0;
        self.renderer.load_scene(&mut self.gpu, desc, &self.store)?;
        Ok(())
    }

    pub fn add_effect(&mut self, effect: &ScreenEffect) -> Result<usize> {
        self.renderer.add_effect(&mut self.gpu, &self.store, effect)
    }

    pub fn rewind(&mut self) {
        self.frame = 0;
        self.clock = 0.0;
    }

    pub fn draw(&mut self, timing: Option<&mut Timing>) -> Result<()> {
        self.step(false, timing)
    }

    pub fn picture(&mut self, name: &str) -> Result<Vec<u8>> {
        self.step(true, None)?;
        self.gpu.wait_idle()?;
        let size = SIZE[0] as usize * SIZE[1] as usize * 4;
        let pixels = self.gpu.read(self.readback, size)?;
        save_png(&self.folder.join(format!("{name}.png")), SIZE, &pixels)?;
        Ok(pixels)
    }

    pub fn time(&self) -> f32 {
        self.clock
    }

    fn step(&mut self, keep: bool, timing: Option<&mut Timing>) -> Result<()> {
        let view = View {
            eye: self.eye,
            forward: (self.target - self.eye).normalize(),
            vertical_fov: FIELD,
            time: self.time(),
            delta: self.speed / 60.0,
            reset: self.frame == 0,
            debug: 0,
        };
        let start = Instant::now();
        let mut commands = self.renderer.render(&mut self.gpu, &view, &self.environment)?;
        if keep {
            commands.copy_to_buffer(self.renderer.screen(), self.readback)?;
        }
        commands.submit()?;
        self.frame += 1;
        self.clock += self.speed / 60.0;
        if let Some(timing) = timing {
            timing.add(start.elapsed().as_secs_f32() * 1000.0, &self.renderer.stats());
        }
        Ok(())
    }

    pub fn finish(self) -> Result<()> {
        let messages = self.gpu.validation_messages();
        println!("validation messages: {messages}");
        if messages > 0 {
            return Err(Error::new("example.validation", "Vulkan reported problems"));
        }
        Ok(())
    }
}

impl Timing {
    pub fn add(&mut self, milliseconds: f32, stats: &FrameStats<'_>) {
        self.cpu.push(milliseconds - stats.wait_milliseconds);
        self.frames += 1;
        for pass in stats.passes {
            match self.passes.iter_mut().find(|(name, _)| *name == pass.name) {
                Some((_, total)) => *total += pass.milliseconds,
                None => self.passes.push((pass.name, pass.milliseconds)),
            }
        }
    }

    pub fn total(&self) -> f32 {
        self.passes.iter().map(|(_, sum)| sum).sum::<f32>() / self.frames.max(1) as f32
    }

    pub fn report(&mut self, names: &[&str]) {
        self.cpu.sort_unstable_by(f32::total_cmp);
        let frames = self.frames.max(1) as f32;
        let total = self.total();
        let named = self.passes.iter().filter(|(name, _)| names.contains(name));
        let detail: Vec<_> = named
            .map(|(name, sum)| format!("{name} {:.3}", sum / frames))
            .collect();
        println!(
            "  cpu {:.3} ms, gpu {total:.2} ms, {}",
            self.cpu.get(self.cpu.len() / 2).copied().unwrap_or(0.0),
            detail.join(", ")
        );
    }
}

pub fn difference(a: &[u8], b: &[u8], area: &[bool]) -> f32 {
    let pairs = a.chunks(4).zip(b.chunks(4)).zip(area);
    let inside = pairs.filter(|(_, inside)| **inside);
    let sums = inside.map(|((a, b), _)| {
        a.iter()
            .zip(b)
            .map(|(a, b)| u32::from(a.abs_diff(*b)))
            .sum::<u32>()
    });
    let (sum, count) = sums.fold((0.0, 0.0), |(sum, count), value| {
        (sum + f64::from(value), count + 3.0)
    });
    (sum / f64::max(count, 1.0)) as f32
}

pub fn changed(a: &[u8], b: &[u8], limit: u8) -> Vec<bool> {
    a.chunks(4)
        .zip(b.chunks(4))
        .map(|(a, b)| a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > limit))
        .collect()
}

pub fn floor(material: usize, half: f32) -> SceneMesh {
    let mut mesh = Mesh::default();
    mesh.quad(
        [
            [-half, 0.0, half],
            [half, 0.0, half],
            [half, 0.0, -half],
            [-half, 0.0, -half],
        ],
        [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        [0.0, 1.0, 0.0],
    );
    SceneMesh {
        parts: vec![(MaterialId(material), mesh)],
        flexible: false,
    }
}

pub fn colored(color: [f32; 3], roughness: f32) -> Material {
    Material {
        color,
        roughness,
        ..Material::default()
    }
}

pub fn cube(material: usize) -> SceneMesh {
    let mut mesh = Mesh::default();
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        for normal in [axis, -axis] {
            let side = vec3(axis.y, axis.z, axis.x);
            let (u, v) = (side, normal.cross(side));
            let corner = |a: f32, b: f32| ((normal + u * a + v * b) * 0.5).to_array();
            let corners = [
                corner(-1.0, -1.0),
                corner(1.0, -1.0),
                corner(1.0, 1.0),
                corner(-1.0, 1.0),
            ];
            mesh.quad(
                corners,
                [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                normal.to_array(),
            );
        }
    }
    SceneMesh {
        parts: vec![(MaterialId(material), mesh)],
        flexible: false,
    }
}

pub fn ball(rings: u32, bumps: f32) -> Mesh {
    bumpy(rings, bumps, 0.2)
}

pub fn bumpy(rings: u32, bumps: f32, height: f32) -> Mesh {
    let mut mesh = Mesh::default();
    let columns = rings * 2;
    for ring in 0..=rings {
        for column in 0..=columns {
            let (v, u) = (ring as f32 / rings as f32, column as f32 / columns as f32);
            let (up, around) = (v * PI, u * TAU);
            let normal = vec3(up.sin() * around.cos(), up.cos(), up.sin() * around.sin());
            let reach = 1.0 + height * (around * bumps).sin() * up.sin();
            mesh.vertices.push(Vertex {
                position: (normal * reach).to_array(),
                normal: encode_normal(normal.to_array()),
                uv: [u, v],
            });
        }
    }
    for corner in (0..rings).flat_map(|ring| (0..columns).map(move |column| ring * (columns + 1) + column)) {
        let below = corner + columns + 1;
        mesh.indices
            .extend([corner, corner + 1, below, corner + 1, below + 1, below]);
    }
    mesh
}

pub fn single(material: usize, mesh: Mesh) -> SceneMesh {
    SceneMesh {
        parts: vec![(MaterialId(material), mesh)],
        flexible: false,
    }
}

pub fn place(mesh: usize, position: Vec3) -> Instance {
    Instance {
        mesh: MeshId(mesh),
        transform: Affine3A::from_translation(position),
        visibility: Visibility::Solid,
        motion: Motion::Still,
    }
}

pub fn block(half: Vec3) -> Mesh {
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
