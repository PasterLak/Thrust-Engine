use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use thrust_asset::{AssetStore, save_png};
use thrust_core::math::{Quat, Vec3};
use thrust_core::{Error, Result};
use thrust_gpu::{BufferId, BufferKind, Gpu, GpuConfig};
use thrust_platform::{Flow, Window};
use thrust_render::{Environment, Renderer, RendererConfig, SceneDesc, Style, View};

pub const FIELD: f32 = 1.05;
pub const FONTS: [&str; 3] = [
    "C:/Windows/Fonts/segoeui.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/System/Library/Fonts/Supplemental/Arial.ttf",
];

pub struct Shown {
    pub gpu: Gpu,
    pub renderer: Renderer,
    pub size: [u32; 2],
    pub reset: bool,
    font: Option<usize>,
    folder: PathBuf,
    readback: Option<BufferId>,
    pub time: f32,
    pub field: f32,
}

#[derive(Clone, Copy)]
pub struct Beat {
    last: Instant,
    drawn: u32,
}

#[allow(dead_code)]
impl Beat {
    pub fn start() -> Self {
        Self {
            last: Instant::now(),
            drawn: 0,
        }
    }

    pub fn turn(
        &mut self,
        shown: &mut Shown,
        window: &Window,
        play: impl FnOnce(&mut Shown, f32) -> Result<()>,
    ) -> Result<Flow> {
        let delta = self.last.elapsed().as_secs_f32().min(0.05);
        self.last = Instant::now();
        if shown.follow(window)? {
            play(shown, delta)?;
            self.drawn += 1;
        }
        if number("--frames=") != Some(self.drawn) {
            return Ok(Flow::Continue);
        }
        shown.finish()?;
        Ok(Flow::Exit)
    }
}

pub fn asked(name: &str) -> bool {
    std::env::args().any(|argument| argument == name)
}

pub fn number(name: &str) -> Option<u32> {
    std::env::args().find_map(|text| text.strip_prefix(name)?.parse().ok())
}

#[allow(dead_code)]
pub fn facing(forward: Vec3, up: Vec3) -> Quat {
    let side = forward.cross(up).normalize_or(forward.any_orthonormal_vector());
    let turn = thrust_core::math::Mat3::from_cols(side, side.cross(forward), -forward);
    Quat::from_mat3(&turn).normalize()
}

fn roll(facing: Quat) -> f32 {
    let (forward, right) = (facing * Vec3::NEG_Z, facing * Vec3::X);
    let level = forward.cross(Vec3::Y).normalize_or(Vec3::X);
    right.dot(level.cross(forward)).atan2(right.dot(level))
}

impl Shown {
    pub fn new(window: Option<&Window>, name: &str, desc: &SceneDesc) -> Result<Self> {
        let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../.cache")
            .join(name);
        std::fs::create_dir_all(&folder).map_err(Error::wrap("example.cache", folder.display()))?;
        let store = Arc::new(AssetStore::folder(&folder, &folder));
        let validation = asked("--validation");
        let mut gpu = Gpu::new(GpuConfig { validation }, window)?;
        let size = window.map_or_else(
            || {
                let wide = number("--wide=").unwrap_or(1280);
                [wide, wide * 9 / 16]
            },
            Window::size,
        );
        let config = RendererConfig {
            output: size,
            target_milliseconds: 9.0,
            fixed_scale: window.is_none().then_some(1.0),
        };
        let mut renderer = Renderer::new(&mut gpu, &config, &store)?;
        gpu.finish_pipelines()?;
        renderer.load_scene(&mut gpu, desc, &store)?;
        let bytes = FONTS.iter().find_map(|path| std::fs::read(path).ok());
        let font = bytes.map(|bytes| renderer.sheet().add_font(&bytes)).transpose()?;
        let readback = match window {
            Some(_) => None,
            None => Some(gpu.create_buffer(u64::from(size[0] * size[1] * 4), BufferKind::Readback)?),
        };
        Ok(Self {
            gpu,
            renderer,
            size,
            reset: true,
            font,
            folder,
            readback,
            time: 0.0,
            field: FIELD,
        })
    }

    pub fn write(&mut self, text: &str, place: [f32; 2], size: f32, alpha: u8) {
        let Some(font) = self.font else { return };
        let style = Style {
            font,
            size: size * self.size[1] as f32 / 720.0,
            color: [235, 240, 250, alpha],
            outline: 1.5,
            edge: [0, 0, 0, alpha],
        };
        self.renderer.sheet().text(text, place, &style);
    }

    pub fn lines(&mut self, lines: &[&str]) {
        let step = self.size[1] as f32 / 720.0 * 22.0;
        for (row, line) in lines.iter().enumerate() {
            self.write(line, [step, step * (row as f32 + 1.4)], 16.0, 230);
        }
    }

    pub fn draw(
        &mut self,
        window: Option<&Window>,
        (eye, facing): (Vec3, Quat),
        environment: &Environment,
        delta: f32,
    ) -> Result<()> {
        self.time += delta;
        let view = View {
            eye,
            forward: facing * Vec3::NEG_Z,
            vertical_fov: self.field,
            time: self.time,
            delta: delta.max(1e-3),
            reset: std::mem::take(&mut self.reset),
            debug: 0,
        };
        self.renderer.roll(roll(facing));
        let mut commands = self.renderer.render(&mut self.gpu, &view, environment)?;
        match window {
            Some(window) => commands.submit_and_present(self.renderer.screen(), window.size()),
            None => {
                if let Some(readback) = self.readback {
                    commands.copy_to_buffer(self.renderer.screen(), readback)?;
                }
                commands.submit()
            }
        }
    }

    pub fn follow(&mut self, window: &Window) -> Result<bool> {
        let size = window.size();
        if size.contains(&0) {
            return Ok(false);
        }
        self.size = size;
        self.renderer.resize(&mut self.gpu, size)?;
        Ok(true)
    }

    pub fn save(&mut self, name: &str) -> Result<f32> {
        let Some(readback) = self.readback else {
            return Ok(0.0);
        };
        self.gpu.wait_idle()?;
        let bytes = self.size[0] as usize * self.size[1] as usize * 4;
        let pixels = self.gpu.read(readback, bytes)?;
        save_png(&self.folder.join(format!("{name}.png")), self.size, &pixels)?;
        let bright = pixels.iter().step_by(4).filter(|red| **red > 60).count();
        Ok(bright as f32 * 4.0 / pixels.len() as f32)
    }

    pub fn finish(&self) -> Result<()> {
        let messages = self.gpu.validation_messages();
        println!("validation messages: {messages}");
        if messages > 0 {
            return Err(Error::new("example.validation", "Vulkan reported problems"));
        }
        Ok(())
    }
}

#[allow(dead_code)]
pub fn far(meters: f64) -> String {
    match meters.abs() {
        size if size < 1000.0 => format!("{meters:.0} m"),
        size if size < 1.0e6 => format!("{:.1} km", meters / 1.0e3),
        size if size < 1.0e9 => format!("{:.0} thousand km", meters / 1.0e6),
        _ => format!("{:.1} million km", meters / 1.0e9),
    }
}
