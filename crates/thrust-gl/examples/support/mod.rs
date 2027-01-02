#![allow(dead_code)]

pub mod effects;
pub mod embers;
pub mod gallery;
pub mod landing;
pub mod layers;
pub mod lighting;
pub mod looks;
pub mod moving;
pub mod panini;
pub mod planets;
pub mod scene;
pub mod screens;
pub mod shifting;
pub mod solar;
pub mod splats;
pub mod surfaces;
pub mod window;
pub mod worlds;

use scene::{shots, village, write_textures};
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Instant;
use thrust_asset::{AssetStore, TextureCoding, save_png};
use thrust_core::math::Vec3;
use thrust_core::{Error, Result};
use thrust_raster::{
    Backend, Environment, Globe, Quality, Relief, Renderer, RendererConfig, Ring, Rough, SceneDesc,
    SceneHost, Space, View,
};

pub const SIZE: [u32; 2] = [1280, 720];

pub fn asked(name: &str) -> bool {
    std::env::args().any(|argument| argument == name)
}

pub fn number<T: FromStr>(name: &str, otherwise: T) -> T {
    let mut arguments = std::env::args().skip_while(|argument| argument != name);
    let text = arguments.nth(1);
    text.and_then(|text| text.parse().ok()).unwrap_or(otherwise)
}

pub fn cache(name: &str) -> Result<PathBuf> {
    let root = if cfg!(target_os = "ios") {
        std::env::temp_dir()
    } else {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.cache")
    };
    let folder = root.join(name);
    std::fs::create_dir_all(&folder).map_err(Error::wrap("example.cache", folder.display()))?;
    Ok(folder)
}

pub fn show<B: Backend>(stage: &mut Stage<B>, suffix: &str) -> Result<()> {
    let measured = asked("--measure");
    write_textures(&stage.folder)?;
    println!("{}", stage.renderer.device_name()?);
    let desc = village(number("--grass", 20_000), 600);
    let start = Instant::now();
    stage.load(&desc)?;
    stage.renderer.wait_idle()?;
    println!("scene loaded in {:.1} ms", start.elapsed().as_secs_f32() * 1000.0);
    println!(
        "memory {:?}, texture side {}",
        stage.renderer.memory(),
        stage.renderer.texture_side()
    );
    for shot in shots() {
        (stage.eye, stage.target, stage.environment) = (shot.eye, shot.target, shot.environment);
        stage.frame = 0;
        if measured {
            let mut timing = Timing::default();
            for frame in 0..460 {
                stage.draw((frame >= 60).then_some(&mut timing))?;
            }
            timing.report(shot.name);
            println!("  {:?}", stage.renderer.stats());
        } else {
            for _ in 0..3 {
                stage.draw(None)?;
            }
            stage.picture(&format!("{}-{suffix}", shot.name))?;
        }
    }
    stage.finish()
}

pub struct Stage<B: Backend> {
    pub renderer: Renderer<B>,
    pub environment: Environment,
    pub eye: Vec3,
    pub target: Vec3,
    pub fov: Option<f32>,
    pub frame: u32,
    pub folder: PathBuf,
    pub store: Arc<AssetStore>,
}

#[derive(Default)]
pub struct Timing {
    pub cpu: Vec<f32>,
    pub gpu: Vec<f32>,
    pub whole: Vec<f32>,
}

impl<B: Backend> Stage<B> {
    pub fn new(folder: PathBuf, context: B::Context, quality: Quality) -> Result<Self> {
        let config = RendererConfig {
            output: SIZE,
            quality: Quality {
                frame_budget: number("--budget", 0.0),
                fresh_shadows: asked("--fresh-shadows"),
                ..quality
            },
            coding: if asked("--etc2") {
                Some(TextureCoding::Etc2)
            } else if asked("--plain") {
                Some(TextureCoding::Plain)
            } else {
                None
            },
        };
        let start = Instant::now();
        let renderer = Renderer::new(context, &config)?;
        renderer.wait_idle()?;
        println!(
            "renderer ready in {:.1} ms",
            start.elapsed().as_secs_f32() * 1000.0
        );
        Ok(Self {
            renderer,
            environment: Environment::default(),
            eye: Vec3::Y,
            target: Vec3::ZERO,
            fov: None,
            frame: 0,
            store: Arc::new(AssetStore::folder(&folder, &folder)),
            folder,
        })
    }

    pub fn load(&mut self, desc: &SceneDesc) -> Result<()> {
        self.frame = 0;
        self.renderer.load_scene(desc, &self.store).map(|_| ())
    }

    pub fn time(&self) -> f32 {
        self.frame as f32 / 60.0
    }

    pub fn view(&self) -> View {
        View {
            eye: self.eye,
            forward: (self.target - self.eye).normalize(),
            vertical_fov: self.fov.unwrap_or(0.9),
            time: self.time(),
            delta: 1.0 / 60.0,
            reset: self.frame == 0,
            debug: 0,
        }
    }

    pub fn draw(&mut self, timing: Option<&mut Timing>) -> Result<()> {
        let view = self.view();
        let start = Instant::now();
        self.renderer.render(&view, &self.environment)?;
        self.frame += 1;
        if let Some(timing) = timing {
            timing.cpu.push(start.elapsed().as_secs_f32() * 1000.0);
            self.renderer.wait_idle()?;
            timing.whole.push(start.elapsed().as_secs_f32() * 1000.0);
            timing.gpu.extend(self.renderer.stats().gpu_milliseconds);
        }
        Ok(())
    }

    pub fn picture(&mut self, name: &str) -> Result<Vec<u8>> {
        self.draw(None)?;
        let pixels = self.renderer.read_picture()?;
        save_png(&self.folder.join(format!("{name}.png")), SIZE, &pixels)?;
        Ok(pixels)
    }

    pub fn finish(&self) -> Result<()> {
        let problems = self.renderer.problems()?;
        println!("errors and debug messages: {problems}");
        if problems > 0 {
            return Err(Error::new("example.problems", "the driver reported problems"));
        }
        Ok(())
    }
}

impl Timing {
    pub fn report(&mut self, label: &str) {
        let middle = |values: &mut Vec<f32>| {
            values.sort_unstable_by(f32::total_cmp);
            let last = values.len().saturating_sub(1);
            [values.len() / 2, last * 99 / 100].map(|index| values.get(index).copied().unwrap_or(0.0))
        };
        let mean = |values: &[f32]| values.iter().sum::<f32>() / values.len().max(1) as f32;
        let means = [&self.cpu, &self.gpu, &self.whole].map(|values| mean(values));
        let ([cpu, slow_cpu], [gpu, slow_gpu]) = (middle(&mut self.cpu), middle(&mut self.gpu));
        let [whole, slow_whole] = middle(&mut self.whole);
        println!(
            "{label}: whole {whole:.3} ms (99 % {slow_whole:.3}), cpu {cpu:.3} ms (99 % {slow_cpu:.3}), gpu {gpu:.3} ms (99 % {slow_gpu:.3}), median of {}, mean cpu {:.3} gpu {:.3} whole {:.3}",
            self.cpu.len(),
            means[0],
            means[1],
            means[2]
        );
    }
}

pub fn difference(a: &[u8], b: &[u8]) -> f32 {
    let colors = |pixels: &[u8]| {
        let mut sums = vec![[0.0f32; 3]; 80 * 45];
        for (index, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (index % SIZE[0] as usize / 16, index / SIZE[0] as usize / 16);
            for channel in 0..3 {
                sums[y * 80 + x][channel] += f32::from(pixel[channel]) / 256.0;
            }
        }
        sums
    };
    let (a, b) = (colors(a), colors(b));
    let pairs = a.iter().flatten().zip(b.iter().flatten());
    pairs.map(|(a, b)| (a - b).abs()).sum::<f32>() / (a.len() * 3) as f32
}
