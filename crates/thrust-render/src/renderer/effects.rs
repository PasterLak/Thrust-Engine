use super::Renderer;
use super::passes::Pass;
use crate::frame::{FrameData, PushData};
use thrust_core::Result;
use thrust_core::bytemuck::bytes_of;
use thrust_gpu::{BufferId, BufferKind, Commands, Dispatch, Gpu, ImageId, Resource};

const PIXEL_BYTES: u64 = 16;
const SHUTTER_SECONDS: f32 = 1.0 / 60.0;
const LONGEST_SHUTTER: f32 = 1.5;
pub(super) const PATH_PASS: &str = "path";

#[derive(Default)]
pub(super) struct PathTracer {
    pub wanted: bool,
    pub samples: u32,
    buffer: Option<BufferId>,
}

impl Renderer {
    pub fn trace_paths(&mut self, wanted: bool) {
        self.paths.wanted = wanted;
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

    pub(super) fn prepare_effects(&mut self, gpu: &mut Gpu) -> Result<()> {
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
        if self.settings.motion_blur > 0.0 || self.settings.depth_of_field > 0.0 {
            self.targets.ensure_lens(gpu, self.output)?;
        }
        Ok(())
    }

    pub(super) fn apply_effects(&mut self, gpu: &Gpu, data: &mut FrameData) -> Result<()> {
        data.aperture = self.settings.depth_of_field;
        data.focus = self.focus;
        data.paper_white = self.settings.paper_white.unwrap_or(0.0);
        let exposed = SHUTTER_SECONDS / data.delta.max(1e-4);
        data.shutter = self.settings.motion_blur * exposed.min(LONGEST_SHUTTER);
        if let Some(buffer) = self.paths.buffer {
            let still = self.previous.is_some_and(|before| {
                before.eye == data.eye && before.forward == data.forward && before.tan_y == data.tan_y
            });
            self.paths.samples = if still && data.reset == 0 {
                self.paths.samples + 1
            } else {
                1
            };
            data.samples = self.paths.samples;
            data.accumulated = gpu.address(buffer)?;
        }
        if let Some([picture, tiles]) = self.targets.lens.filter(|_| lens_active(data)) {
            data.picture = picture.slot();
            data.lens_tiles = tiles.slot();
        }
        Ok(())
    }

    pub(super) fn record_paths(
        &self,
        commands: &mut Commands<'_>,
        plain: &PushData,
        resolved: ImageId,
    ) -> Result<()> {
        let Some(sums) = self.paths.buffer.map(Resource::Buffer) else {
            return Ok(());
        };
        commands.dispatch(&Dispatch {
            name: PATH_PASS,
            pipeline: self.pipelines[22],
            push: bytes_of(plain),
            groups: self.output.map(|side| side.div_ceil(8)),
            reads: &[
                Resource::Image(self.targets.sky),
                Resource::Image(self.targets.shelter),
                Resource::Image(self.targets.fog_sum),
                Resource::Buffer(self.exposure),
            ],
            writes: &[sums],
        })?;
        commands.dispatch(&Dispatch {
            name: PATH_PASS,
            pipeline: self.pipelines[25],
            push: bytes_of(plain),
            groups: self.output.map(|side| side.div_ceil(8)),
            reads: &[sums],
            writes: &[Resource::Image(resolved)],
        })
    }

    pub(super) fn record_lens(
        &self,
        commands: &mut Commands<'_>,
        data: &FrameData,
        plain: &PushData,
        [depth, resolved]: [ImageId; 2],
    ) -> Result<ImageId> {
        let Some([picture, tiles]) = self.targets.lens.filter(|_| lens_active(data)) else {
            return Ok(resolved);
        };
        commands.dispatch(&Dispatch {
            name: "lens",
            pipeline: self.pipelines[23],
            push: bytes_of(plain),
            groups: data.size.map(|side| side.div_ceil(128)),
            reads: &[Resource::Image(depth), Resource::Image(self.targets.motion)],
            writes: &[Resource::Image(tiles), Resource::Buffer(self.exposure)],
        })?;
        self.dispatch(
            commands,
            &Pass {
                name: "lens",
                shader: 24,
                groups: self.output.map(|side| side.div_ceil(8)),
                push: *plain,
                reads: &[depth, self.targets.motion, tiles, resolved],
                writes: &[picture],
            },
        )?;
        Ok(picture)
    }
}

fn lens_active(data: &FrameData) -> bool {
    data.samples == 0 && (data.shutter > 0.0 || data.aperture > 0.0)
}
