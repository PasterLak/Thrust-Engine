mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use support::yard;
use thrust_asset::{AssetStore, save_png};
use thrust_core::math::{I64Vec3, Vec3};
use thrust_core::world::Shift;
use thrust_core::{Error, Result};
use thrust_gpu::{BufferId, BufferKind, Gpu, GpuConfig, ImageId};
use thrust_render::{Renderer, RendererConfig, Settings};

const SIZE: [u32; 2] = [1920, 1080];
const PIXELS: usize = (SIZE[0] * SIZE[1]) as usize;
const HALF_STEP: f32 = 1.0 / 120.0;
const WARMUP: u32 = 32;
const PAIRS: u32 = 8;
const APART: u32 = 8;
const REPEATED: f64 = 0.4;
const PANEL: [f32; 4] = [80.0, 60.0, 420.0, 90.0];

struct Eye {
    gpu: Gpu,
    renderer: Renderer,
    pages: [BufferId; 2],
    moved: Vec3,
}

struct Shot {
    screen: Vec<u8>,
    generated: Option<Vec<u8>>,
}

#[derive(Default)]
struct Score {
    sums: [f64; 4],
    hard: [f64; 2],
    count: f64,
}

fn expect(holds: bool, reason: &'static str) -> Result<()> {
    if holds {
        println!("ok {reason}");
        return Ok(());
    }
    Err(Error::new("between.example", format!("failed: {reason}")))
}

fn apart(a: &[u8], b: &[u8]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(a, b)| f64::from(a.abs_diff(*b)))
        .sum::<f64>()
        * 4.0
        / 3.0
        / a.len() as f64
}

fn mixed(a: &[u8], b: &[u8]) -> Vec<u8> {
    a.iter().zip(b).map(|(a, b)| a.midpoint(*b)).collect()
}

fn moving_error(picture: &[u8], truth: &[u8], ends: [&[u8]; 2]) -> f64 {
    let (mut sum, mut count) = (0.0, 0.0);
    for index in 0..PIXELS {
        let pixel = index * 4..index * 4 + 3;
        let moved = pixel
            .clone()
            .any(|byte| ends[0][byte].abs_diff(ends[1][byte]) > 24);
        if moved {
            sum += pixel
                .map(|byte| f64::from(picture[byte].abs_diff(truth[byte])))
                .sum::<f64>();
            count += 3.0;
        }
    }
    sum / f64::max(count, 1.0)
}

impl Eye {
    fn new(store: &Arc<AssetStore>, generate: bool, scale: f32) -> Result<Self> {
        let validation = std::env::args().any(|argument| argument == "--validation");
        let mut gpu = Gpu::new(GpuConfig { validation }, None::<&thrust_platform::Window>)?;
        let config = RendererConfig {
            output: SIZE,
            target_milliseconds: 100.0,
            fixed_scale: Some(scale),
        };
        let mut renderer = yard::renderer(&mut gpu, &config, store)?;
        renderer.load_scene(&mut gpu, &yard::scene(), store)?;
        let before = gpu.reserved_memory();
        let settings = Settings {
            generate_frames: generate,
            ..renderer.settings()
        };
        renderer.apply(&mut gpu, settings)?;
        if generate {
            let grown = gpu.reserved_memory() - before;
            println!("video memory: {:.1} MB", grown as f64 / f64::from(1 << 20));
        }
        let bytes = PIXELS as u64 * 4;
        Ok(Self {
            renderer,
            pages: [
                gpu.create_buffer(bytes, BufferKind::Readback)?,
                gpu.create_buffer(bytes, BufferKind::Readback)?,
            ],
            gpu,
            moved: Vec3::ZERO,
        })
    }

    fn jump(&mut self) {
        let cells = if self.moved == Vec3::ZERO { 1 } else { -1 };
        let shift = Shift(I64Vec3::new(cells, 0, cells));
        self.renderer.shift(shift);
        self.moved += shift.meters();
    }

    fn step(&mut self, time: f32, delta: f32, keep: bool) -> Result<Option<Shot>> {
        yard::move_things(&mut self.renderer, time, self.moved);
        self.renderer.sheet().rect(PANEL, [30, 40, 60, 255]).circle(
            thrust_core::math::vec2(290.0, 105.0),
            30.0,
            [240, 200, 40, 255],
        );
        let mut view = yard::view(time, delta, time == 0.0);
        view.eye -= self.moved;
        let mut commands = self.renderer.render(&mut self.gpu, &view, &yard::environment())?;
        let generated = self.renderer.generated_picture();
        if keep {
            commands.copy_to_buffer(self.renderer.screen(), self.pages[0])?;
            if let Some(picture) = generated {
                commands.copy_to_buffer(picture, self.pages[1])?;
            }
        }
        commands.submit()?;
        if !keep {
            return Ok(None);
        }
        let read = |_: ImageId| self.gpu.read(self.pages[1], PIXELS * 4);
        Ok(Some(Shot {
            screen: self.gpu.read(self.pages[0], PIXELS * 4)?,
            generated: generated.map(read).transpose()?,
        }))
    }
}

fn panel_bytes(picture: &[u8]) -> Vec<u8> {
    let [left, top, width, height] = PANEL.map(|side| side as usize);
    (top + 2..top + height - 2)
        .flat_map(|row| {
            let start = (row * SIZE[0] as usize + left + 2) * 4;
            picture[start..start + (width - 4) * 4].iter().copied()
        })
        .collect()
}

fn save_sheet(folder: &Path, name: &str, truth: &[u8], generated: &[u8], blend: &[u8]) -> Result<()> {
    let [width, height] = SIZE.map(|side| side as usize);
    let error = |picture: &[u8]| -> Vec<u8> {
        picture
            .chunks(4)
            .zip(truth.chunks(4))
            .flat_map(|(a, b)| {
                let off = |channel: usize| a[channel].abs_diff(b[channel]).saturating_mul(4);
                [off(0), off(1), off(2), 255]
            })
            .collect()
    };
    let errors = [error(generated), error(blend)];
    let rows = [[truth, truth], [generated, blend], [&errors[0], &errors[1]]];
    let mut sheet = Vec::with_capacity(PIXELS * 4 * 6);
    for [left, right] in rows {
        for row in 0..height {
            let line = row * width * 4..(row + 1) * width * 4;
            sheet.extend_from_slice(&left[line.clone()]);
            sheet.extend_from_slice(&right[line]);
        }
    }
    save_png(
        &folder.join(format!("{name}.png")),
        [SIZE[0] * 2, SIZE[1] * 3],
        &sheet,
    )
}

fn compare(store: &Arc<AssetStore>, folder: &Path, scale: f32) -> Result<u32> {
    println!("{}x{}, render scale {scale}", SIZE[0], SIZE[1]);
    let mut truth = Eye::new(store, false, scale)?;
    let mut plain = Eye::new(store, false, scale)?;
    let repeat = std::env::args().any(|argument| argument == "--repeat");
    let shifted = std::env::args().any(|argument| argument == "--shifted");
    let mut half = Eye::new(store, !repeat, scale)?;
    println!("  renderers made");
    let mut score = Score::default();
    let mut costs: Vec<(&str, f32)> = Vec::new();
    let mut last: Option<Shot> = None;
    let mut switched = 0.0;
    let mut still_panel = true;
    let frames = WARMUP + PAIRS * APART;
    for frame in 0..=frames {
        let time = frame as f32 * HALF_STEP * 2.0;
        let sampled = frame > WARMUP && frame % APART == 0;
        let keep = sampled || (frame + 1) % APART == 0;
        let middle = if frame > 0 {
            truth.step(time - HALF_STEP, HALF_STEP, sampled)?
        } else {
            None
        };
        let exact = truth.step(time, HALF_STEP, sampled)?;
        let other = plain.step(time, HALF_STEP * 2.0, sampled)?;
        if shifted && sampled {
            half.jump();
        }
        let shot = half.step(time, HALF_STEP * 2.0, keep)?;
        for pass in half.renderer.stats().passes {
            if ["keep", "flow", "between"].contains(&pass.name) && frame > WARMUP {
                match costs.iter_mut().find(|(name, _)| *name == pass.name) {
                    Some((_, sum)) => *sum += pass.milliseconds,
                    None => costs.push((pass.name, pass.milliseconds)),
                }
            }
        }
        if let (Some(middle), Some(exact), Some(other), Some(shot), Some(before)) =
            (&middle, &exact, &other, &shot, &last)
        {
            let generated = match &shot.generated {
                Some(generated) => generated,
                None if repeat => &shot.screen,
                None => return Err(Error::new("between.example", "no picture was generated")),
            };
            let blend = mixed(&before.screen, &shot.screen);
            let ends = [&before.screen[..], &shot.screen[..]];
            switched += apart(&other.screen, &shot.screen);
            still_panel &= panel_bytes(generated) == panel_bytes(&shot.screen);
            let errors = [
                apart(generated, &middle.screen),
                apart(&blend, &middle.screen),
                apart(&shot.screen, &middle.screen),
                apart(&shot.screen, &exact.screen),
            ];
            for (sum, error) in score.sums.iter_mut().zip(errors) {
                *sum += error;
            }
            score.hard[0] += moving_error(generated, &middle.screen, ends);
            score.hard[1] += moving_error(&blend, &middle.screen, ends);
            score.count += 1.0;
            if frame == frames {
                let name = format!("between-{:.0}", scale * 100.0);
                save_sheet(folder, &name, &middle.screen, generated, &blend)?;
            }
        }
        if keep {
            last = shot;
        }
    }
    let [generated, blend, repeated, noise] = score.sums.map(|sum| sum / score.count);
    let hard = score.hard.map(|sum| sum / score.count);
    println!("  mean difference to the rendered middle, of 255");
    println!("  generated {generated:.2}, blended {blend:.2}, last frame again {repeated:.2}");
    println!(
        "  where the picture moves: generated {:.2}, blended {:.2}",
        hard[0], hard[1]
    );
    println!("  two rendered runs differ by {noise:.2}");
    for (name, sum) in &costs {
        println!("  {name} {:.3} ms", sum / (frames - WARMUP) as f32);
    }
    println!("  rendered frames with and without generation differ by {switched:.3}");
    if repeat {
        return Ok(half.gpu.validation_messages());
    }
    expect(
        switched < REPEATED,
        "rendered frames change no more than from run to run",
    )?;
    expect(still_panel, "the interface is the same on both pictures")?;
    expect(
        hard[0] < hard[1] * 0.6,
        "generated pictures are closer than blended ones",
    )?;
    Ok(half.gpu.validation_messages())
}

fn main() -> Result<()> {
    let start = Instant::now();
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.cache/between");
    std::fs::create_dir_all(&folder).map_err(Error::wrap("between.cache", folder.display()))?;
    let store = Arc::new(AssetStore::folder(&folder, &folder));
    let mut messages = 0;
    let scales: &[f32] = if std::env::args().any(|argument| argument == "--scaled") {
        &[0.6]
    } else {
        &[1.0]
    };
    for &scale in scales {
        messages = compare(&store, &folder, scale)?;
    }
    println!(
        "validation messages: {messages}, {:.0} s",
        start.elapsed().as_secs_f32()
    );
    expect(messages == 0, "Vulkan reported nothing")
}
