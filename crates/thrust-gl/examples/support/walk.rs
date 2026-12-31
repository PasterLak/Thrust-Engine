use crate::chimes::{Bell, Chimes};
use crate::scene::{shots, village};
use std::sync::Arc;
use std::time::Instant;
use thrust_asset::{AssetStore, TextureCoding};
use thrust_audio::Output;
use thrust_core::math::Vec3;
use thrust_core::{Error, Result};
use thrust_gl::{Environment, Quality, Renderer, RendererConfig, SceneHost, View};
use thrust_platform::{Flow, GlConfig, GlContext, GlFlavor, Host, Input, Window, WindowConfig};

const PACK: &str = "village.pack";
const REPORT_SECONDS: f32 = 5.0;
const FRAME_BUDGET: f32 = 12.0;
const TURN: f32 = 2.5;
const STEEPEST: f32 = 1.2;
const PACE: f32 = 5.0;

struct Walk {
    begun: Instant,
    renderer: Option<Renderer>,
    sound: Option<Output>,
    bell: Bell,
    environment: Environment,
    eye: Vec3,
    turn: [f32; 2],
    time: f32,
    last: Instant,
    fresh: bool,
    size: [u32; 2],
    report: Report,
}

#[derive(Default)]
struct Report {
    frames: u32,
    time: f32,
    longest: f32,
    drawing: f32,
}

fn store() -> Result<Arc<AssetStore>> {
    if let Some(file) = thrust_platform::packaged_file(PACK) {
        return AssetStore::pack_within(&file.path, file.part).map(Arc::new);
    }
    Err(Error::new("example.pack", format!("{PACK} is missing")))
}

impl Host for Walk {
    fn start(&mut self, window: &Window) -> Result<()> {
        let context = GlContext::for_window(
            window,
            GlConfig {
                flavor: GlFlavor::Embedded,
                debug: cfg!(debug_assertions),
                vertical_sync: true,
            },
        )?;
        let config = RendererConfig {
            output: window.size(),
            quality: Quality {
                frame_budget: FRAME_BUDGET,
                ..Quality::phone()
            },
            coding: Some(TextureCoding::Etc2),
        };
        let mut renderer = Renderer::new(context, &config)?;
        let device = renderer.device_name()?;
        println!("{device}, shaders after {:.2?}", self.begun.elapsed());
        renderer.load_scene(&village(20_000, 600), &store()?)?;
        println!(
            "scene after {:.2?}, {:?}",
            self.begun.elapsed(),
            renderer.memory()
        );
        self.renderer = Some(renderer);
        match Output::start(Chimes::new(self.bell.clone())) {
            Ok(sound) => self.sound = Some(sound),
            Err(error) => println!("no sound: {error}"),
        }
        self.last = Instant::now();
        Ok(())
    }

    fn pause(&mut self, paused: bool) {
        println!("{}", if paused { "paused" } else { "resumed" });
        if let Some(Err(error)) = self.sound.as_ref().map(|sound| sound.set_playing(!paused)) {
            println!("sound: {error}");
        }
        self.last = Instant::now();
        self.report = Report::default();
    }

    fn frame(&mut self, window: &Window, input: &Input) -> Result<Flow> {
        let step = self.last.elapsed().as_secs_f32();
        self.last = Instant::now();
        self.time += step;
        self.walk(input, step.min(0.1));
        let (sin, cos) = self.turn[0].sin_cos();
        let (rise, flat) = self.turn[1].sin_cos();
        let view = View {
            eye: self.eye,
            forward: Vec3::new(sin * flat, rise, -cos * flat),
            vertical_fov: 0.9,
            time: self.time,
            delta: step,
            reset: self.fresh,
            debug: 0,
        };
        let size = window.size();
        if size != self.size {
            self.size = size;
            println!("window {size:?}, free {:?}", window.safe_area());
        }
        let Some(renderer) = &mut self.renderer else {
            return Ok(Flow::Exit);
        };
        renderer.resize(size)?;
        renderer.render(&view, &self.environment)?;
        self.report.drawing += self.last.elapsed().as_secs_f32();
        renderer.present()?;
        if std::mem::take(&mut self.fresh) {
            println!("first picture after {:.2?}", self.begun.elapsed());
            return Ok(Flow::Continue);
        }
        self.report.count(step, renderer)?;
        Ok(Flow::Continue)
    }
}

impl Walk {
    fn walk(&mut self, input: &Input, step: f32) {
        for touch in &input.touches {
            if touch.began {
                self.bell.ring();
                println!("finger {} at {:.2?}", touch.id, touch.place);
            }
            if touch.start[0] < 0.5 {
                let [x, y] = [0, 1].map(|axis| (touch.place[axis] - touch.start[axis]) * 4.0);
                let (sin, cos) = self.turn[0].sin_cos();
                let way = Vec3::new(cos * x - sin * -y, 0.0, sin * x + cos * y);
                self.eye += way.clamp_length_max(1.0) * PACE * step;
            } else {
                self.turn[0] += touch.moved[0] * TURN;
                self.turn[1] = (self.turn[1] - touch.moved[1] * TURN).clamp(-STEEPEST, STEEPEST);
            }
        }
    }
}

impl Report {
    fn count(&mut self, step: f32, renderer: &Renderer) -> Result<()> {
        self.frames += 1;
        self.time += step;
        self.longest = self.longest.max(step);
        if self.time < REPORT_SECONDS {
            return Ok(());
        }
        let mean = |sum: f32| sum * 1000.0 / self.frames as f32;
        println!(
            "frame {:.2} ms, longest {:.2}, drawing {:.2}, gpu {:.2?}, problems {}",
            mean(self.time),
            self.longest * 1000.0,
            mean(self.drawing),
            renderer.stats().gpu_milliseconds,
            renderer.problems()?
        );
        *self = Self::default();
        Ok(())
    }
}

pub fn play() -> Result<()> {
    let now = Instant::now();
    let [street, ..] = shots();
    println!("fast cores: {}", thrust_platform::fast_cores());
    let mut walk = Walk {
        begun: now,
        renderer: None,
        sound: None,
        bell: Bell::default(),
        environment: street.environment,
        eye: street.eye,
        turn: [0.13, -0.04],
        time: 0.0,
        last: now,
        fresh: true,
        size: [0; 2],
        report: Report::default(),
    };
    let config = WindowConfig {
        title: "Thrust phone".into(),
        width: 1280,
        height: 720,
    };
    thrust_platform::run(config, &mut walk)
}
