use super::Renderer;
use super::passes::{Declaring, image, images};
use super::pipelines::Flat;
use super::shaders::Shader;
use crate::OwnAir;
use crate::backdrops::Shown;
use crate::frame::{FrameData, PushData};
use crate::paths::PathSettings;
use thrust_asset::Backdrop;
use thrust_core::Result;
use thrust_gpu::{BufferId, BufferKind, Format, Gpu, Groups, ImageId, Resource, Usage};

const PIXEL_BYTES: u64 = 16;
const SHUTTER_SECONDS: f32 = 1.0 / 60.0;
const LONGEST_SHUTTER: f32 = 1.5;
pub(super) const PATH_PASS: &str = "path";

pub(super) struct PathTracer {
    pub wanted: bool,
    pub settings: PathSettings,
    pub samples: u32,
    pub rounds: u32,
    pub held: bool,
    pub shown: Option<BufferId>,
    first: u32,
    buffer: Option<BufferId>,
}

impl Default for PathTracer {
    fn default() -> Self {
        Self {
            wanted: false,
            settings: PathSettings::default(),
            samples: 0,
            rounds: 1,
            held: false,
            shown: None,
            first: 1,
            buffer: None,
        }
    }
}

impl PathTracer {
    pub fn buffer(&self) -> Option<BufferId> {
        self.buffer
    }

    fn gather(&mut self, still: bool) {
        if self.held {
            return;
        }
        let before = if still { self.samples } else { 0 };
        self.first = before + 1;
        self.samples = before + self.rounds.max(1);
    }
}

impl Renderer {
    pub fn trace_paths(&mut self, wanted: bool) {
        self.paths.wanted = wanted;
    }

    pub fn set_paths(&mut self, settings: PathSettings) {
        if settings != self.paths.settings {
            self.paths.settings = settings;
            self.paths.samples = 0;
        }
    }

    pub fn paths(&self) -> PathSettings {
        self.paths.settings
    }

    pub fn path_samples(&self) -> u32 {
        self.paths.samples
    }

    pub fn focus_at(&mut self, distance: Option<f32>) {
        self.focus = distance.unwrap_or(0.0);
    }

    pub(super) fn switch_range(&mut self, gpu: &mut Gpu) -> Result<bool> {
        let wanted = self.settings.paper_white.is_some();
        let granted = gpu.set_wide_range(wanted)?;
        if granted {
            self.targets.ensure_wide_screen(gpu, self.output)?;
        }
        Ok(granted == wanted)
    }

    pub(super) fn forget_paths(&mut self, gpu: &mut Gpu) -> Result<()> {
        self.paths.samples = 0;
        match self.paths.buffer.take() {
            Some(buffer) => gpu.release_buffer(buffer),
            None => Ok(()),
        }
    }

    pub fn set_backdrop(&mut self, gpu: &mut Gpu, backdrop: Option<&Backdrop>) -> Result<()> {
        let shown = backdrop.map(|backdrop| Shown::new(gpu, backdrop)).transpose()?;
        if let Some(old) = std::mem::replace(&mut self.backdrop, shown) {
            old.release(gpu);
        }
        self.restart = true;
        Ok(())
    }

    pub fn set_own_air(&mut self, air: Option<OwnAir>) {
        self.restart |= air.is_some() != self.own_air.is_some();
        self.own_air = air.map(OwnAir::held);
    }

    pub fn turn_backdrop(&mut self, turn: f32, strength: f32) {
        if let Some(backdrop) = &mut self.backdrop {
            backdrop.turn = turn;
            backdrop.strength = strength.max(0.0);
        }
    }

    pub(super) fn prepare_lines(&mut self, gpu: &mut Gpu) -> Result<()> {
        self.line_records = None;
        self.sheet_records = None;
        let color = match self.settings.paper_white {
            Some(_) => Format::Rgba16Float,
            None => Format::Rgba8Unorm,
        };
        if self.lines.count() > 0 {
            self.pipelines.wake_flat(gpu, Flat::Lines, color)?;
            self.lines.upload(gpu)?;
            self.line_records = self.lines.address(gpu)?;
        }
        if self.sheet.count() > 0 && !self.headset {
            self.pipelines.wake_flat(gpu, Flat::Sheet, color)?;
            self.sheet_records = self.sheet.prepare(gpu)?;
        }
        Ok(())
    }

    pub(super) fn prepare_effects(&mut self, gpu: &mut Gpu) -> Result<()> {
        let floating = self
            .scene
            .as_ref()
            .is_some_and(|scene| scene.particles.groups() > 0);
        if floating && self.steps_plainly() {
            self.pipelines.ensure(gpu, Shader::ParticleStepPlain)?;
        }
        if self.scene.as_ref().is_some_and(|scene| scene.particles.gathers()) {
            self.pipelines.ensure(gpu, Shader::ParticleGather)?;
            self.pipelines.ensure(gpu, Shader::ParticleLamps)?;
        }
        if self.paths.wanted {
            self.pipelines.ensure(gpu, Shader::Path)?;
            self.pipelines.ensure(gpu, Shader::PathFilter)?;
        }
        let paths = &mut self.paths;
        if !paths.wanted {
            paths.samples = 0;
            if let Some(buffer) = paths.buffer.take() {
                gpu.release_buffer(buffer)?;
            }
        } else if paths.buffer.is_none() {
            let pixels = u64::from(self.output[0]) * u64::from(self.output[1]);
            paths.buffer = Some(gpu.create_buffer(pixels * PIXEL_BYTES, BufferKind::Device)?);
        }
        Ok(())
    }

    pub(super) fn apply_effects(&mut self, gpu: &mut Gpu, data: &mut FrameData) -> Result<()> {
        let lens = if self.composed { 0.0 } else { 1.0 };
        data.aperture = self.settings.depth_of_field * lens;
        data.focus = self.focus;
        data.paper_white = self.settings.paper_white.unwrap_or(0.0);
        let exposed = SHUTTER_SECONDS / data.delta.max(1e-4);
        data.shutter = lens * self.settings.motion_blur * exposed.min(LONGEST_SHUTTER);
        if let Some(light) = self.paths.shown {
            data.samples = 1;
            data.accumulated = gpu.address(light)?;
            data.paths = PathSettings {
                denoise: 0.0,
                ..self.paths.settings
            }
            .data();
        } else if let Some(buffer) = self.paths.buffer {
            let still = self.previous.is_some_and(|before| {
                before.eye == data.eye
                    && before.forward == data.forward
                    && before.tan_y == data.tan_y
                    && before.bend == data.bend
                    && before.up == data.up
            });
            self.paths.gather(still && data.reset == 0);
            data.samples = self.paths.samples;
            data.accumulated = gpu.address(buffer)?;
        }
        if lens_active(data) {
            data.picture = self.targets.frame.lens.slot();
            data.lens_tiles = self.targets.frame.lens_tiles.slot();
        }
        let seen = if lens_active(data) {
            self.targets.frame.lens
        } else {
            self.targets.resolved[self.history().0]
        };
        self.write_screen_effects(gpu, data, seen)
    }

    pub(super) fn declare_paths(&self, declaring: &mut Declaring<'_>, push: PushData, resolved: ImageId) {
        let Some(sums) = self.paths.shown.or(self.paths.buffer).map(Resource::Buffer) else {
            return;
        };
        let resting = self.paths.held || self.paths.shown.is_some();
        let turns = if resting {
            0..0
        } else {
            self.paths.first..self.paths.samples + 1
        };
        let groups = self.output.map(|side| side.div_ceil(8));
        let launch = if self.pipelines.launched {
            Groups::Rays(self.output)
        } else {
            Groups::Count(groups)
        };
        for turn in turns {
            let push = PushData { source: turn, ..push };
            declaring
                .tracing(PATH_PASS, Shader::Path, push, launch)
                .reads(
                    Usage::Compute,
                    &[image(self.targets.fog_sum), Resource::Buffer(self.exposure)],
                )
                .writes(Usage::Compute, &[sums]);
        }
        declaring
            .compute(PATH_PASS, Shader::PathFilter, push, groups)
            .reads(Usage::Compute, &[sums])
            .writes(Usage::Compute, &[image(resolved)]);
    }

    pub(super) fn declare_lens(
        &self,
        declaring: &mut Declaring<'_>,
        data: &FrameData,
        push: PushData,
        [depth, resolved]: [ImageId; 2],
    ) -> ImageId {
        if !lens_active(data) {
            return resolved;
        }
        let frame = &self.targets.frame;
        let (picture, tiles) = (frame.lens, image(frame.lens_tiles));
        let exposure = Resource::Buffer(self.exposure);
        let seen = images([depth, frame.motion]);
        let size = data.size.map(|side| side.div_ceil(128));
        declaring
            .compute("lens", Shader::LensTiles, push, size)
            .reads(Usage::Compute, &seen)
            .writes(Usage::Compute, &[tiles, exposure]);
        let output = self.output.map(|side| side.div_ceil(8));
        declaring
            .compute("lens", Shader::Lens, push, output)
            .reads(Usage::Compute, &seen)
            .reads(Usage::Compute, &[tiles, image(resolved), exposure])
            .writes(Usage::Compute, &[image(picture)]);
        picture
    }
}

fn lens_active(data: &FrameData) -> bool {
    data.samples == 0 && (data.shutter > 0.0 || data.aperture > 0.0)
}
