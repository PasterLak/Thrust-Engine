use super::Renderer;
use super::effects::PATH_PASS;
use crate::paths::PathSettings;
use crate::sun::Environment;
use thrust_core::bytemuck::{self, cast_slice};
use thrust_core::math::Vec3;
use thrust_core::{Error, Result};
use thrust_gpu::{BufferId, BufferKind, Gpu};
use thrust_scene::View;

const SETTLE_LIMIT: u32 = 600;
const TURN_MILLISECONDS: f32 = 250.0;
const MOST_ROUNDS: u32 = 16;
const FRAMES_BETWEEN_CHANGES: u32 = 4;
const FIRST_MEASURE: u32 = 16;
const LUMINANCE: Vec3 = Vec3::new(0.2126, 0.7152, 0.0722);

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct StillDesc {
    pub paths: PathSettings,
    pub samples: u32,
    pub noise: Option<f32>,
    pub settle_frames: u32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct StillProgress {
    pub samples: u32,
    pub noise: Option<f32>,
}

#[derive(Clone, Debug)]
pub struct Still {
    pub size: [u32; 2],
    pub samples: u32,
    pub noise: f32,
    pub pixels: Vec<u8>,
    pub light: Vec<[f32; 3]>,
}

impl Default for StillDesc {
    fn default() -> Self {
        Self {
            paths: PathSettings::fine(),
            samples: 1024,
            noise: None,
            settle_frames: 30,
        }
    }
}

impl Renderer {
    pub fn render_still(
        &mut self,
        gpu: &mut Gpu,
        view: &View,
        environment: &Environment,
        desc: &StillDesc,
        mut watch: impl FnMut(&StillProgress) -> bool,
    ) -> Result<Still> {
        self.still_ready(gpu)?;
        let before = (self.paths.wanted, self.paths.settings);
        let shot = View {
            reset: false,
            ..*view
        };
        self.trace_paths(false);
        let outcome = self
            .settle_still(gpu, view, environment, desc.settle_frames)
            .and_then(|()| {
                self.set_paths(desc.paths);
                self.trace_paths(true);
                self.gather_still(gpu, &shot, environment, desc, &mut watch)
            });
        self.paths.rounds = 1;
        self.trace_paths(before.0);
        self.set_paths(before.1);
        outcome
    }

    pub fn develop(
        &mut self,
        gpu: &mut Gpu,
        view: &View,
        environment: &Environment,
        light: &[[f32; 3]],
    ) -> Result<Vec<u8>> {
        self.still_ready(gpu)?;
        let pixels = self.output[0] as usize * self.output[1] as usize;
        if light.len() != pixels {
            return Err(Error::new(
                "render.still",
                format!("{} values do not fill {:?}", light.len(), self.output),
            ));
        }
        let sums: Vec<[f32; 4]> = light
            .iter()
            .map(|color| {
                let bright = Vec3::from_array(*color).dot(LUMINANCE);
                [color[0], color[1], color[2], bright * bright]
            })
            .collect();
        let buffer = gpu.create_buffer(bytes_of_sums(pixels), BufferKind::Upload)?;
        let before = (self.paths.wanted, self.paths.settings);
        self.trace_paths(true);
        self.paths.shown = Some(buffer);
        let shot = View {
            reset: false,
            ..*view
        };
        let outcome = gpu
            .write(buffer, 0, cast_slice(&sums))
            .and_then(|()| self.picture(gpu, &shot, environment));
        self.paths.shown = None;
        self.trace_paths(before.0);
        self.set_paths(before.1);
        self.paths.samples = 0;
        gpu.release_buffer(buffer)?;
        outcome
    }

    fn still_ready(&self, gpu: &Gpu) -> Result<()> {
        if !gpu.caps().rays {
            return Err(Error::new(
                "render.rays",
                "stills need a graphics card with ray tracing",
            ));
        }
        if self.settings.paper_white.is_some() {
            return Err(Error::new(
                "render.still",
                "turn HDR display output off for stills",
            ));
        }
        Ok(())
    }

    fn settle_still(
        &mut self,
        gpu: &mut Gpu,
        view: &View,
        environment: &Environment,
        frames: u32,
    ) -> Result<()> {
        for frame in 0..SETTLE_LIMIT {
            if frame >= frames && (frames == 0 || self.textures_settled()) {
                break;
            }
            let view = View {
                reset: view.reset && frame == 0,
                ..*view
            };
            self.render(gpu, &view, environment)?.submit()?;
        }
        Ok(())
    }

    fn gather_still(
        &mut self,
        gpu: &mut Gpu,
        view: &View,
        environment: &Environment,
        desc: &StillDesc,
        watch: &mut impl FnMut(&StillProgress) -> bool,
    ) -> Result<Still> {
        let wanted = desc.samples.max(2);
        let mut steady = 0;
        let mut measure = FIRST_MEASURE;
        self.paths.samples = 0;
        loop {
            let done = self.paths.samples;
            self.paths.rounds = self.paths.rounds.min(wanted.saturating_sub(done).max(1));
            let rounds = self.paths.rounds;
            self.render(gpu, view, environment)?.submit()?;
            let samples = self.paths.samples;
            steady += 1;
            if steady >= FRAMES_BETWEEN_CHANGES {
                steady = 0;
                self.paths.rounds = next_rounds(rounds, self.path_milliseconds());
            }
            let noise = match desc.noise {
                Some(_) if samples >= measure => {
                    measure = samples + samples / 4;
                    Some(noise(&self.read_sums(gpu)?, samples))
                }
                _ => None,
            };
            let go_on = watch(&StillProgress { samples, noise });
            let clean = noise.zip(desc.noise).is_some_and(|(noise, limit)| noise <= limit);
            if samples >= wanted || clean || !go_on {
                break;
            }
        }
        let samples = self.paths.samples;
        let sums = self.read_sums(gpu)?;
        self.paths.held = true;
        let pixels = self.picture(gpu, view, environment);
        self.paths.held = false;
        Ok(Still {
            size: self.output,
            samples,
            noise: noise(&sums, samples),
            pixels: pixels?,
            light: sums
                .iter()
                .map(|sum| [0, 1, 2].map(|channel| sum[channel] / samples as f32))
                .collect(),
        })
    }

    fn path_milliseconds(&self) -> f32 {
        self.timings
            .iter()
            .filter(|pass| pass.name == PATH_PASS)
            .map(|pass| pass.milliseconds)
            .sum()
    }

    fn picture(&mut self, gpu: &mut Gpu, view: &View, environment: &Environment) -> Result<Vec<u8>> {
        let bytes = self.output[0] as usize * self.output[1] as usize * 4;
        let target = gpu.create_buffer(bytes as u64, BufferKind::Readback)?;
        let outcome = self.expose(gpu, view, environment, target, bytes);
        gpu.release_buffer(target)?;
        outcome
    }

    fn expose(
        &mut self,
        gpu: &mut Gpu,
        view: &View,
        environment: &Environment,
        target: BufferId,
        bytes: usize,
    ) -> Result<Vec<u8>> {
        let mut commands = self.render(gpu, view, environment)?;
        commands.copy_to_buffer(self.screen(), target)?;
        commands.submit()?;
        gpu.read(target, bytes)
    }

    fn read_sums(&mut self, gpu: &mut Gpu) -> Result<Vec<[f32; 4]>> {
        let source = self
            .paths
            .buffer()
            .ok_or_else(|| Error::new("render.still", "no light was gathered"))?;
        let bytes = bytes_of_sums(self.output[0] as usize * self.output[1] as usize);
        let target = gpu.create_buffer(bytes, BufferKind::Readback)?;
        let outcome = gpu
            .copy_buffer(source, target, bytes)
            .and_then(|()| gpu.read(target, bytes as usize));
        gpu.release_buffer(target)?;
        Ok(bytemuck::pod_collect_to_vec(&outcome?))
    }
}

fn bytes_of_sums(pixels: usize) -> u64 {
    pixels as u64 * 16
}

fn next_rounds(rounds: u32, milliseconds: f32) -> u32 {
    if milliseconds <= 0.0 {
        return rounds;
    }
    let one = milliseconds / rounds as f32;
    ((TURN_MILLISECONDS / one) as u32).clamp(1, (rounds * 2).min(MOST_ROUNDS))
}

fn noise(sums: &[[f32; 4]], samples: u32) -> f32 {
    let count = samples.max(2) as f32;
    let bright = |sum: &[f32; 4]| Vec3::from_slice(sum).dot(LUMINANCE) / count;
    let mean = sums.iter().map(|sum| f64::from(bright(sum))).sum::<f64>() / sums.len().max(1) as f64;
    let floor = (mean as f32 * 0.1).max(1e-6);
    let total: f64 = sums
        .iter()
        .map(|sum| {
            let light = bright(sum);
            let spread = (sum[3] / count - light * light).max(0.0) / (count - 1.0);
            f64::from(spread.sqrt() / (light + floor))
        })
        .sum();
    (total / sums.len().max(1) as f64) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sums(low: f32, high: f32, samples: u32) -> Vec<[f32; 4]> {
        let half = samples as f32 / 2.0;
        let sum = (low + high) * half;
        vec![[sum, sum, sum, (low * low + high * high) * half]; 9]
    }

    #[test]
    fn noise_halves_with_four_times_the_samples() {
        let (few, many) = (noise(&sums(0.5, 1.5, 64), 64), noise(&sums(0.5, 1.5, 256), 256));
        assert!((few / many - 2.0).abs() < 0.02, "{few} {many}");
        assert!(noise(&sums(1.0, 1.0, 64), 64) < 1e-3);
    }

    #[test]
    fn a_turn_grows_slowly_and_stays_short() {
        assert_eq!(next_rounds(1, 10.0), 2);
        assert_eq!(next_rounds(8, 80.0), 16);
        assert_eq!(next_rounds(4, 1000.0), 1);
        assert_eq!(next_rounds(1, 900.0), 1);
        assert_eq!(next_rounds(3, 0.0), 3);
    }
}
