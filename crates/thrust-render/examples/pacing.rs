#![allow(unsafe_code)]

mod support;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use support::yard;
use thrust_asset::AssetStore;
use thrust_core::math::Vec3;
use thrust_core::{Error, Result};
use thrust_gpu::{Gpu, GpuConfig, Latency, LowLatency, Pacing, PresentRecord};
use thrust_render::{Renderer, RendererConfig, Settings};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId, WindowLevel};

const WINDOW: [u32; 2] = [640, 360];
const WARMUP: Duration = Duration::from_millis(900);
const PER_ROW: Duration = Duration::from_millis(2600);
const SYNCS: [Pacing; 3] = [Pacing::Latest, Pacing::Steady, Pacing::Immediate];

struct Counting;

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static OUTSIDE: Cell<bool> = const { Cell::new(false) };
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if !OUTSIDE.get() {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) };
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[derive(Clone, Copy)]
struct Load {
    name: &'static str,
    output: [u32; 2],
    work: Duration,
}

#[derive(Clone, Copy)]
struct Row {
    load: Load,
    pacing: Pacing,
    latency: Latency,
    generate: bool,
}

struct Shown {
    window: Arc<Window>,
    gpu: Gpu,
    renderer: Renderer,
}

struct Bench {
    rows: Vec<Row>,
    row: usize,
    started: Instant,
    first: Instant,
    last: Instant,
    fresh: bool,
    frames: u32,
    allocations: usize,
    records: Vec<PresentRecord>,
    shown: Option<Shown>,
    outcome: Result<()>,
}

fn argument(name: &str) -> bool {
    std::env::args().any(|argument| argument == name)
}

fn value(name: &str) -> Option<f32> {
    let mut arguments = std::env::args().skip_while(|argument| argument != name);
    arguments.nth(1)?.parse().ok()
}

fn rows() -> Vec<Row> {
    let heavy = Load {
        name: "gpu-bound",
        output: [2560, 1440],
        work: Duration::ZERO,
    };
    let busy = Load {
        name: "cpu-bound",
        output: [640, 360],
        work: Duration::from_millis(12),
    };
    let light = Load {
        name: "light",
        output: [1280, 720],
        work: Duration::from_millis(1),
    };
    let generate = argument("--generate");
    let all = [heavy, busy, light];
    let loads = match value("--load").map(|load| load as usize) {
        Some(load) if load < all.len() => &all[load..=load],
        _ => &all[..],
    };
    let modes = [
        (LowLatency::Off, true),
        (LowLatency::On, false),
        (LowLatency::On, true),
        (LowLatency::Boost, true),
    ];
    let limit = value("--limit");
    let mut rows = Vec::new();
    for load in loads {
        for pacing in SYNCS {
            for (mode, vendor) in modes {
                if generate && vendor && mode != LowLatency::Off {
                    continue;
                }
                let latency = Latency {
                    mode,
                    vendor,
                    frame_limit: limit,
                };
                rows.push(Row {
                    load: *load,
                    pacing,
                    latency,
                    generate: false,
                });
                if generate {
                    rows.push(Row {
                        load: *load,
                        pacing,
                        latency,
                        generate: true,
                    });
                }
            }
        }
    }
    let wanted = value("--row").map(|row| row as usize);
    rows.into_iter()
        .enumerate()
        .filter(|(index, _)| wanted.is_none_or(|row| row == *index))
        .map(|(_, row)| row)
        .collect()
}

fn part(sorted: &[f32], share: f32) -> f32 {
    let last = sorted.len().saturating_sub(1);
    sorted
        .get((last as f32 * share).round() as usize)
        .copied()
        .unwrap_or(0.0)
}

impl Shown {
    fn new(target: &ActiveEventLoop) -> Result<Self> {
        let attributes = Window::default_attributes()
            .with_title("pacing")
            .with_active(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_position(PhysicalPosition::new(40, 40))
            .with_inner_size(PhysicalSize::new(WINDOW[0], WINDOW[1]));
        let window = target
            .create_window(attributes)
            .map_err(Error::wrap("pacing.window", "create window"))?;
        let window = Arc::new(window);
        let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.cache/between");
        std::fs::create_dir_all(&folder).map_err(Error::wrap("pacing.cache", folder.display()))?;
        let store = Arc::new(AssetStore::folder(&folder, &folder));
        let validation = argument("--validation");
        let mut gpu = Gpu::new(GpuConfig { validation }, Some(&window))?;
        let config = RendererConfig {
            output: [1280, 720],
            target_milliseconds: 100.0,
            fixed_scale: Some(1.0),
        };
        let mut renderer = yard::renderer(&mut gpu, &config, &store)?;
        renderer.load_scene(&mut gpu, &yard::scene(), &store)?;
        let watched = gpu.watch_presents(true)?;
        println!("{}, present times: {watched}", gpu.caps().name);
        println!(
            "{:<10} {:<8} {:<14} {:>5} {:>6} | {:>13} | {:>21}",
            "load",
            "sync",
            "low latency",
            "fps",
            "shown",
            "latency 50 99",
            "interval 5 50 95 dev | allocations"
        );
        Ok(Self {
            window,
            gpu,
            renderer,
        })
    }

    fn prepare(&mut self, row: &Row) -> Result<()> {
        self.renderer.resize(&mut self.gpu, row.load.output)?;
        self.gpu.set_pacing(row.pacing)?;
        self.gpu.set_latency(row.latency)?;
        let settings = Settings {
            generate_frames: row.generate,
            ..self.renderer.settings()
        };
        self.renderer.apply(&mut self.gpu, settings)
    }

    fn draw(&mut self, row: &Row, time: f32, delta: f32) -> Result<()> {
        let start = Instant::now();
        while start.elapsed() < row.load.work {
            std::hint::spin_loop();
        }
        yard::move_things(&mut self.renderer, time, Vec3::ZERO);
        self.renderer
            .sheet()
            .rect([40.0, 40.0, 200.0, 40.0], [30, 40, 60, 255]);
        let view = yard::view(time, delta, false);
        let commands = self.renderer.render(&mut self.gpu, &view, &yard::environment())?;
        commands.submit_and_present(self.renderer.screen(), self.window.inner_size().into())
    }
}

impl Bench {
    fn frame(&mut self) -> Result<bool> {
        let Some(shown) = &mut self.shown else {
            return Ok(true);
        };
        let row = self.rows[self.row];
        if std::mem::take(&mut self.fresh) {
            shown.prepare(&row)?;
            self.started = Instant::now();
            self.last = self.started;
        }
        let now = Instant::now();
        let delta = now.duration_since(self.last).as_secs_f32().clamp(0.001, 0.05);
        self.last = now;
        OUTSIDE.set(false);
        let drawn = shown.draw(&row, now.duration_since(self.first).as_secs_f32(), delta);
        OUTSIDE.set(true);
        drawn?;
        if self.started.elapsed() < WARMUP {
            shown.gpu.take_presents(&mut self.records);
            self.records.clear();
            self.frames = 0;
            self.allocations = ALLOCATIONS.load(Ordering::Relaxed);
            return Ok(true);
        }
        self.frames += 1;
        shown.gpu.take_presents(&mut self.records);
        if self.started.elapsed() < PER_ROW {
            return Ok(true);
        }
        let vendor = shown.gpu.has_vendor_pacing();
        let allocations = ALLOCATIONS.load(Ordering::Relaxed) - self.allocations;
        self.report(&row, vendor, allocations);
        self.records.clear();
        self.row += 1;
        self.fresh = true;
        Ok(self.row < self.rows.len())
    }

    fn report(&self, row: &Row, vendor: bool, allocations: usize) {
        let real = self.records.iter().filter(|record| !record.generated);
        let mut latency: Vec<_> = real
            .map(|record| record.shown.duration_since(record.input).as_secs_f32() * 1000.0)
            .collect();
        latency.sort_unstable_by(f32::total_cmp);
        let mut steps: Vec<_> = self
            .records
            .windows(2)
            .map(|pair| pair[1].shown.duration_since(pair[0].shown).as_secs_f32() * 1000.0)
            .collect();
        steps.sort_unstable_by(f32::total_cmp);
        let mean = steps.iter().sum::<f32>() / steps.len().max(1) as f32;
        let spread = steps.iter().map(|step| (step - mean).powi(2)).sum::<f32>();
        let seconds = (PER_ROW - WARMUP).as_secs_f32();
        let mode = match (row.latency.mode, vendor) {
            (LowLatency::Off, _) => "off",
            (_, false) => "on, engine",
            (LowLatency::On, true) => "on, driver",
            (LowLatency::Boost, true) => "boost, driver",
        };
        let mode = format!("{mode}{}", if row.generate { " x2" } else { "" });
        println!(
            "{:<10} {:<8} {mode:<14} {:>5.0} {:>6.0} | {:>6.1} {:>6.1} | {:>5.1} {:>5.1} {:>5.1} {:>4.1} | {allocations:>6}",
            row.load.name,
            format!("{:?}", row.pacing),
            self.frames as f32 / seconds,
            self.records.len() as f32 / seconds,
            part(&latency, 0.5),
            part(&latency, 0.99),
            part(&steps, 0.05),
            part(&steps, 0.5),
            part(&steps, 0.95),
            (spread / steps.len().max(1) as f32).sqrt(),
        );
    }
}

impl ApplicationHandler for Bench {
    fn resumed(&mut self, target: &ActiveEventLoop) {
        match Shown::new(target) {
            Ok(shown) => {
                shown.window.request_redraw();
                self.shown = Some(shown);
            }
            Err(error) => {
                self.outcome = Err(error);
                target.exit();
            }
        }
    }

    fn window_event(&mut self, target: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => target.exit(),
            WindowEvent::RedrawRequested => match self.frame() {
                Ok(true) => {
                    if let Some(shown) = &self.shown {
                        shown.window.request_redraw();
                    }
                }
                Ok(false) => target.exit(),
                Err(error) => {
                    self.outcome = Err(error);
                    target.exit();
                }
            },
            _ => {}
        }
    }
}

fn main() -> Result<()> {
    let events = EventLoop::new().map_err(Error::wrap("pacing.events", "event loop"))?;
    OUTSIDE.set(true);
    events.set_control_flow(ControlFlow::Poll);
    let now = Instant::now();
    let mut bench = Bench {
        rows: rows(),
        row: 0,
        started: now,
        first: now,
        last: now,
        fresh: true,
        frames: 0,
        allocations: 0,
        records: Vec::with_capacity(4096),
        shown: None,
        outcome: Ok(()),
    };
    events
        .run_app(&mut bench)
        .map_err(Error::wrap("pacing.events", "event loop"))?;
    bench.outcome?;
    let messages = bench.shown.map_or(0, |shown| shown.gpu.validation_messages());
    println!("validation messages: {messages}");
    if messages > 0 {
        return Err(Error::new("pacing.validation", "Vulkan reported problems"));
    }
    Ok(())
}
