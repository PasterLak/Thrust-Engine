#![allow(dead_code)]

pub mod scene;

use std::path::PathBuf;
use std::time::Instant;
use thrust_asset::{AssetStore, TextureCoding, save_png};
use thrust_core::math::Vec3;
use thrust_core::{Error, Result};
use thrust_gl::{Environment, Quality, Renderer, RendererConfig, SceneDesc, View};
use thrust_platform::{GlConfig, GlContext, GlFlavor};

pub const SIZE: [u32; 2] = [1280, 720];

pub fn asked(name: &str) -> bool {
    std::env::args().any(|argument| argument == name)
}

pub fn cache(name: &str) -> Result<PathBuf> {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.cache")
        .join(name);
    std::fs::create_dir_all(&folder).map_err(Error::wrap("example.cache", folder.display()))?;
    Ok(folder)
}

pub struct Stage {
    pub renderer: Renderer,
    pub environment: Environment,
    pub eye: Vec3,
    pub target: Vec3,
    pub frame: u32,
    pub folder: PathBuf,
    pub store: AssetStore,
}

#[derive(Default)]
pub struct Timing {
    pub cpu: Vec<f32>,
    pub gpu: Vec<f32>,
}

impl Stage {
    pub fn new(folder: PathBuf, flavor: GlFlavor, quality: Quality, debug: bool) -> Result<Self> {
        let context = GlContext::offscreen(GlConfig {
            flavor,
            debug,
            vertical_sync: false,
        })?;
        let config = RendererConfig {
            output: SIZE,
            quality,
            coding: if asked("--etc2") {
                Some(TextureCoding::Etc2)
            } else if asked("--plain") {
                Some(TextureCoding::Plain)
            } else {
                None
            },
        };
        Ok(Self {
            renderer: Renderer::new(context, &config)?,
            environment: Environment::default(),
            eye: Vec3::Y,
            target: Vec3::ZERO,
            frame: 0,
            store: AssetStore::folder(&folder, &folder),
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
            vertical_fov: 0.9,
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
        println!("OpenGL errors and debug messages: {problems}");
        if problems > 0 {
            return Err(Error::new("example.problems", "OpenGL reported problems"));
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
        let ([cpu, slow_cpu], [gpu, slow_gpu]) = (middle(&mut self.cpu), middle(&mut self.gpu));
        println!(
            "{label}: cpu {cpu:.3} ms (99 % {slow_cpu:.3}), gpu {gpu:.3} ms (99 % {slow_gpu:.3}), median of {}",
            self.cpu.len()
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
