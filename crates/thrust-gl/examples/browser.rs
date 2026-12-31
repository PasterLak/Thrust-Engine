#[path = "support/keeping.rs"]
mod keeping;
#[path = "support/scene.rs"]
#[allow(dead_code)]
mod scene;
#[path = "support/street_sound.rs"]
mod street_sound;

use scene::{shots, village, write_textures};
use std::path::PathBuf;
use std::sync::Arc;
use street_sound::StreetSound;
use thrust_asset::{AssetStore, TextureCoding, write_plain_pack};
use thrust_core::math::{Vec3, vec3};
use thrust_core::{Error, Result};
use thrust_gl::{Quality, Renderer, RendererConfig, SceneHost, View};
use thrust_platform::{
    Button, Download, Flow, GlConfig, GlContext, GlFlavor, Host, Input, Instant, Key, Rumble, Window,
    WindowConfig, arguments, log, uptime,
};
use thrust_raster::texture_jobs;

const FIRST_SIDE: u32 = 32;
const TURN: f32 = 0.0025;
const DRAG: f32 = 2.5;
const SPEED: f32 = 4.0;
const WARM_FRAMES: usize = 60;

#[derive(PartialEq)]
enum Stage {
    First,
    Rest,
    Refresh(usize),
    Ready,
}

struct Walk {
    renderer: Option<Renderer>,
    sound: Option<StreetSound>,
    south: bool,
    download: Option<Download>,
    store: Option<Arc<AssetStore>>,
    stage: Stage,
    eye: Vec3,
    turn: [f32; 2],
    last: Instant,
    frames: usize,
    wanted: Option<usize>,
    cpu: Vec<f32>,
    gpu: Vec<f32>,
    gaps: Vec<f32>,
    compiled: f32,
    first_picture: f32,
}

fn seconds() -> f32 {
    uptime().as_secs_f32()
}

fn asked(name: &str) -> bool {
    arguments().iter().any(|word| word == name)
}

fn value(name: &str) -> Option<String> {
    arguments().into_iter().skip_while(|word| word != name).nth(1)
}

fn quality() -> Quality {
    if asked("desktop") {
        Quality::desktop()
    } else {
        Quality::phone()
    }
}

fn folder() -> PathBuf {
    if cfg!(target_family = "wasm") {
        PathBuf::from("assets")
    } else {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.cache/web/assets")
    }
}

fn place(coding: TextureCoding, part: &str) -> PathBuf {
    folder().join(format!("{coding:?}-{part}.pack").to_lowercase())
}

fn export() -> Result<()> {
    let folder = folder();
    std::fs::create_dir_all(&folder).map_err(Error::wrap("example.export", folder.display()))?;
    let source = folder.with_file_name("source");
    std::fs::create_dir_all(&source).map_err(Error::wrap("example.export", source.display()))?;
    write_textures(&source)?;
    let store = AssetStore::folder(&source, &source);
    let jobs = texture_jobs(&village(1, 1).materials, &Quality::desktop());
    for coding in [TextureCoding::Bc, TextureCoding::Etc2, TextureCoding::Plain] {
        for (part, side) in [("first", FIRST_SIDE), ("rest", u32::MAX)] {
            let path = place(coding, part);
            let bytes = write_plain_pack(&path, &jobs, &store, coding, side)?;
            log(&format!("{} {bytes} bytes", path.display()));
        }
    }
    Ok(())
}

fn middle(values: &mut [f32]) -> [f32; 2] {
    values.sort_unstable_by(f32::total_cmp);
    let last = values.len().saturating_sub(1);
    [values.len() / 2, last * 99 / 100].map(|index| values.get(index).copied().unwrap_or(0.0))
}

impl Walk {
    fn fetch(&mut self, coding: TextureCoding, part: &str) {
        self.download = Some(Download::start(&place(coding, part).to_string_lossy()));
    }

    fn arrived(&mut self) -> Result<bool> {
        let Some(bytes) = self.download.as_ref().and_then(Download::take) else {
            return Ok(false);
        };
        self.download = None;
        self.store = Some(Arc::new(AssetStore::memory(bytes?)?));
        Ok(true)
    }

    fn load(&mut self, renderer: &mut Renderer) -> Result<()> {
        let arrived = self.arrived()?;
        match self.stage {
            Stage::First if arrived => {
                let Some(store) = &self.store else { return Ok(()) };
                renderer.load_scene(&village(20_000, 600), store)?;
                self.fetch(renderer.coding(), "rest");
                self.stage = Stage::Rest;
            }
            Stage::Rest if arrived => self.stage = Stage::Refresh(0),
            Stage::Refresh(index) => {
                let Some(store) = &self.store else { return Ok(()) };
                self.stage = if renderer.refresh_texture(store, index)? {
                    Stage::Refresh(index + 1)
                } else {
                    log(&format!("all textures after {:.0} ms", seconds() * 1000.0));
                    self.store = None;
                    Stage::Ready
                };
            }
            _ => {}
        }
        Ok(())
    }

    fn steer(&mut self, input: &Input, delta: f32) {
        let pad = input.any_gamepad();
        if pad.pressed(Button::South) {
            log(&format!("gamepad button, stick {:?}", pad.left()));
        }
        self.south = pad.held(Button::South);
        self.turn[0] += input.look[0] * TURN;
        self.turn[1] -= input.look[1] * TURN;
        let mut ahead = input.axis(Key::Back, Key::Forward);
        for touch in &input.touches {
            if touch.start[0] < 0.5 {
                ahead += (touch.start[1] - touch.place[1]).clamp(-0.2, 0.2) * 5.0;
            } else {
                self.turn[0] += touch.moved[0] * DRAG;
                self.turn[1] -= touch.moved[1] * DRAG;
            }
        }
        self.turn[1] = self.turn[1].clamp(-1.4, 1.4);
        let forward = self.forward();
        let right = forward.cross(Vec3::Y).normalize();
        let way = forward * ahead + right * input.axis(Key::Left, Key::Right);
        self.eye += vec3(way.x, 0.0, way.z) * SPEED * delta;
    }

    fn forward(&self) -> Vec3 {
        let [turn, rise] = self.turn;
        vec3(turn.sin() * rise.cos(), rise.sin(), -turn.cos() * rise.cos())
    }

    fn report(&mut self, renderer: &Renderer, size: [u32; 2]) -> Result<()> {
        let [cpu, slow_cpu] = middle(&mut self.cpu);
        let [gpu, slow_gpu] = middle(&mut self.gpu);
        let [gap, slow_gap] = middle(&mut self.gaps);
        log(&format!(
            "report size {size:?} coding {:?} compiled {:.0} ms first picture {:.0} ms cpu {cpu:.2} ms (99 % {slow_cpu:.2}) gpu {gpu:.2} ms (99 % {slow_gpu:.2}, {}) gap {gap:.2} ms (99 % {slow_gap:.2}) problems {} memory {:?} {:?}",
            renderer.coding(),
            self.compiled,
            self.first_picture,
            self.gpu.len(),
            renderer.problems()?,
            renderer.memory(),
            renderer.stats(),
        ));
        Ok(())
    }
}

impl Host for Walk {
    fn rumble(&self, slot: usize) -> Rumble {
        Rumble {
            strong: 0.0,
            weak: if self.south && slot == 0 { 0.4 } else { 0.0 },
        }
    }

    fn start(&mut self, window: &Window) -> Result<()> {
        let wishes = GlConfig {
            flavor: if asked("es") {
                GlFlavor::Embedded
            } else {
                GlFlavor::Desktop
            },
            debug: asked("debug"),
            vertical_sync: !asked("free"),
        };
        let config = RendererConfig {
            output: window.size(),
            quality: quality(),
            coding: None,
        };
        let renderer = Renderer::new(GlContext::for_window(window, wishes)?, &config)?;
        self.compiled = seconds() * 1000.0;
        log(&renderer.device_name()?);
        self.fetch(renderer.coding(), "first");
        self.renderer = Some(renderer);
        if let Err(error) = keeping::try_out() {
            log(&format!("nothing kept: {error}"));
        }
        self.sound = match StreetSound::start(shots()[0].target) {
            Ok(sound) => Some(sound),
            Err(error) => {
                log(&format!("no sound: {error}"));
                None
            }
        };
        Ok(())
    }

    fn frame(&mut self, window: &Window, input: &Input) -> Result<Flow> {
        let Some(mut renderer) = self.renderer.take() else {
            return Ok(Flow::Exit);
        };
        let delta = self.last.elapsed().as_secs_f32();
        self.last = Instant::now();
        self.load(&mut renderer)?;
        if self.stage == Stage::First {
            self.renderer = Some(renderer);
            return Ok(Flow::Continue);
        }
        self.steer(input, delta.min(0.05));
        if let Some(told) = self
            .sound
            .as_mut()
            .and_then(|sound| sound.update(self.eye, self.turn[0], delta))
        {
            log(&told);
        }
        let [street, ..] = shots();
        let view = View {
            eye: self.eye,
            forward: self.forward(),
            vertical_fov: 0.9,
            time: if asked("still") { 1.0 } else { seconds() },
            delta: 1.0 / 60.0,
            reset: self.frames == 0,
            debug: 0,
        };
        let start = Instant::now();
        renderer.resize(window.size())?;
        renderer.render(&view, &street.environment)?;
        let cpu = start.elapsed().as_secs_f32() * 1000.0;
        renderer.present()?;
        if self.frames == 0 {
            self.first_picture = seconds() * 1000.0;
            log(&format!("first picture after {:.0} ms", self.first_picture));
        }
        if self.stage == Stage::Ready && self.wanted.is_some() {
            self.frames += 1;
            if self.frames > WARM_FRAMES {
                self.cpu.push(cpu);
                self.gaps.push(delta * 1000.0);
                self.gpu.extend(renderer.stats().gpu_milliseconds);
            }
            if Some(self.frames) == self.wanted {
                self.report(&renderer, window.size())?;
                if !cfg!(target_family = "wasm") {
                    return Ok(Flow::Exit);
                }
            }
        } else {
            self.frames = self.frames.max(1);
        }
        self.renderer = Some(renderer);
        Ok(Flow::Continue)
    }
}

fn main() -> Result<()> {
    uptime();
    if asked("export") {
        return export();
    }
    let [street, ..] = shots();
    let forward = (street.target - street.eye).normalize();
    let mut walk = Walk {
        renderer: None,
        sound: None,
        south: false,
        download: None,
        store: None,
        stage: Stage::First,
        eye: street.eye,
        turn: [forward.x.atan2(-forward.z), forward.y.asin()],
        last: Instant::now(),
        frames: 0,
        wanted: value("frames").and_then(|count| count.parse().ok()),
        cpu: Vec::with_capacity(4096),
        gpu: Vec::with_capacity(4096),
        gaps: Vec::with_capacity(4096),
        compiled: 0.0,
        first_picture: 0.0,
    };
    let config = WindowConfig {
        title: "Thrust village".into(),
        width: 1280,
        height: 720,
    };
    thrust_platform::run(config, &mut walk)
}
