#[allow(dead_code)]
#[path = "../../thrust-gl/examples/support/scene.rs"]
mod scene;

use scene::{shots, village, write_textures};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use thrust_asset::{AssetStore, TextureJob, TextureKind, load_textures, save_png};
use thrust_core::{Error, Result};
use thrust_gpu::{BufferKind, Gpu, GpuConfig};
use thrust_platform::{Flow, Host, Input, Window, WindowConfig};
use thrust_render::{Renderer, RendererConfig, View};

const PACK: &str = "village.pack";
const REPORT_FRAMES: u32 = 120;

struct Options {
    frames: Option<u32>,
    folder: PathBuf,
    pack: Option<PathBuf>,
    save: Option<PathBuf>,
    picture: Option<PathBuf>,
    milliseconds: f32,
    scale: Option<f32>,
}

struct Show {
    options: Options,
    made: Option<(Gpu, Renderer)>,
    start: Instant,
    drawn: u32,
    since: Instant,
    passes: Vec<(&'static str, f32)>,
}

fn after(name: &str) -> Option<String> {
    let mut arguments = std::env::args().skip_while(|argument| argument != name);
    arguments.nth(1)
}

fn number<T: std::str::FromStr>(name: &str) -> Option<T> {
    after(name)?.parse().ok()
}

fn bundled(folder: &Path) -> Option<PathBuf> {
    let source = std::env::current_exe().ok()?.with_file_name(PACK);
    let place = folder.join(PACK);
    std::fs::copy(source, &place).ok().map(|_| place)
}

fn options() -> Result<Options> {
    let folder = if cfg!(target_os = "ios") {
        std::env::temp_dir().join("../Library/Caches")
    } else {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.cache/traced-window")
    };
    std::fs::create_dir_all(&folder).map_err(Error::wrap("example.cache", folder.display()))?;
    Ok(Options {
        frames: number("--frames"),
        pack: after("--pack").map(PathBuf::from).or_else(|| bundled(&folder)),
        save: after("--save-pack").map(PathBuf::from),
        picture: after("--picture").map(|name| match cfg!(target_os = "ios") {
            true => folder.join(name),
            false => PathBuf::from(name),
        }),
        milliseconds: number("--milliseconds").unwrap_or(16.0),
        scale: number("--scale"),
        folder,
    })
}

impl Host for Show {
    fn start(&mut self, window: &Window) -> Result<()> {
        let options = &self.options;
        let store = Arc::new(match &options.pack {
            Some(pack) => AssetStore::pack(pack)?,
            None => {
                write_textures(&options.folder)?;
                AssetStore::folder(&options.folder, &options.folder)
            }
        });
        let mut gpu = Gpu::new(GpuConfig { validation: false }, Some(window))?;
        let config = RendererConfig {
            output: window.size(),
            target_milliseconds: options.milliseconds,
            fixed_scale: options.scale,
        };
        let mut renderer = Renderer::new(&mut gpu, &config, &store)?;
        println!(
            "{} ready after {:.1} s",
            gpu.caps().name,
            self.start.elapsed().as_secs_f32()
        );
        renderer.load_scene(&mut gpu, &village(20_000, 600), &store)?;
        println!("scene ready after {:.1} s", self.start.elapsed().as_secs_f32());
        if let Some(path) = &options.save {
            store.export(path)?;
        }
        self.made = Some((gpu, renderer));
        self.since = Instant::now();
        Ok(())
    }

    fn frame(&mut self, window: &Window, _: &Input) -> Result<Flow> {
        let Some((gpu, renderer)) = &mut self.made else {
            return Ok(Flow::Exit);
        };
        self.drawn += 1;
        let [street, ..] = shots();
        let view = View {
            eye: street.eye,
            forward: (street.target - street.eye).normalize(),
            vertical_fov: 0.9,
            time: self.drawn as f32 / 60.0,
            delta: 1.0 / 60.0,
            reset: self.drawn == 1,
            debug: 0,
        };
        let size = window.size();
        if size != renderer.output() && !size.contains(&0) {
            renderer.resize(gpu, size)?;
        }
        let last = Some(self.drawn) == self.options.frames;
        let kept = self.options.picture.as_ref().filter(|_| last);
        let [width, height] = renderer.output();
        let bytes = width as usize * height as usize * 4;
        let readback = kept
            .map(|_| gpu.create_buffer(bytes as u64, BufferKind::Readback))
            .transpose()?;
        let mut commands = renderer.render(gpu, &view, &street.environment)?;
        if let Some(buffer) = readback {
            commands.copy_to_buffer(renderer.screen(), buffer)?;
        }
        commands.submit_and_present(renderer.screen(), size)?;
        if let (Some(file), Some(buffer)) = (kept, readback) {
            save_png(file, [width, height], &gpu.read(buffer, bytes)?)?;
        }
        let stats = renderer.stats();
        for pass in stats.passes {
            match self.passes.iter_mut().find(|(name, _)| *name == pass.name) {
                Some((_, sum)) => *sum += pass.milliseconds,
                None => self.passes.push((pass.name, pass.milliseconds)),
            }
        }
        if self.drawn.is_multiple_of(REPORT_FRAMES) {
            let frames = REPORT_FRAMES as f32;
            self.passes.sort_by(|a, b| b.1.total_cmp(&a.1));
            let total: f32 = self.passes.iter().map(|(_, sum)| sum).sum();
            let slowest: Vec<_> = self
                .passes
                .drain(..)
                .take(8)
                .map(|(name, sum)| format!("{name} {:.2}", sum / frames))
                .collect();
            println!(
                "{:.1} frames a second, gpu {:.2} ms, {:?} of {size:?}: {}",
                frames / self.since.elapsed().as_secs_f32(),
                total / frames,
                stats.internal,
                slowest.join(", ")
            );
            self.since = Instant::now();
        }
        if last {
            println!("{} frames, problems {}", self.drawn, gpu.validation_messages());
            return Ok(Flow::Exit);
        }
        Ok(Flow::Continue)
    }
}

fn pack(folder: &Path, target: &Path) -> Result<()> {
    write_textures(folder)?;
    let store = AssetStore::folder(folder, folder);
    let jobs: Vec<_> = village(20_000, 600)
        .materials
        .iter()
        .flat_map(|material| {
            let color = if material.cutout {
                TextureKind::ColorCutout
            } else {
                TextureKind::Color
            };
            [
                (&material.albedo, color),
                (&material.normal, TextureKind::Normal),
                (&material.arm, TextureKind::Data),
                (&material.height, TextureKind::Height),
            ]
        })
        .filter_map(|(path, kind)| path.clone().map(|path| TextureJob { path, kind }))
        .collect();
    load_textures(&jobs, &store, 128)?;
    Renderer::pack_shaders(&store)?;
    store.export(target)
}

fn main() -> Result<()> {
    let config = WindowConfig {
        title: "Thrust traced".into(),
        width: 1280,
        height: 720,
    };
    if let Some(target) = after("--pack-only") {
        return pack(&options()?.folder, Path::new(&target));
    }
    let now = Instant::now();
    let mut show = Show {
        options: options()?,
        made: None,
        start: now,
        drawn: 0,
        since: now,
        passes: Vec::new(),
    };
    thrust_platform::run(config, &mut show)
}
