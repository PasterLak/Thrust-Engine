use super::Renderer;
use super::passes::{Declaring, image, images};
use super::shaders::Shader;
use crate::frame::{FrameData, PushData};
use thrust_core::Result;
use thrust_core::bytemuck::{Pod, Zeroable, bytes_of};
use thrust_gpu::{BufferId, BufferKind, Commands, Format, Gpu, ImageDesc, ImageId, Resource, Usage};

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct BetweenData {
    before: u64,
    field: u64,
    panel: [u32; 2],
    now: u32,
    old: u32,
    result: u32,
    spare: u32,
}

pub(super) struct Between {
    data: [BufferId; 2],
    field: BufferId,
    kept: [ImageId; 2],
    picture: ImageId,
    address: u64,
    ready: bool,
    shown: bool,
    on: bool,
}

fn field(gpu: &mut Gpu, size: [u32; 2]) -> Result<BufferId> {
    gpu.create_buffer(u64::from(size[0]) * u64::from(size[1]) * 4, BufferKind::Device)
}

impl Between {
    fn new(gpu: &mut Gpu, [width, height]: [u32; 2]) -> Result<Self> {
        let desc = ImageDesc {
            width,
            height,
            mips: 1,
            format: Format::Rgba8Unorm,
        };
        let bytes = (size_of::<BetweenData>() + size_of::<FrameData>()) as u64;
        Ok(Self {
            data: [
                gpu.create_buffer(bytes, BufferKind::Upload)?,
                gpu.create_buffer(bytes, BufferKind::Upload)?,
            ],
            field: field(gpu, [width, height])?,
            kept: [gpu.create_target(desc)?, gpu.create_target(desc)?],
            picture: gpu.create_target(desc)?,
            address: 0,
            ready: false,
            shown: false,
            on: true,
        })
    }

    fn resize(&mut self, gpu: &mut Gpu, size: [u32; 2]) -> Result<()> {
        for id in self.kept.into_iter().chain([self.picture]) {
            gpu.resize_target(id, size)?;
        }
        gpu.release_buffer(self.field)?;
        self.field = field(gpu, size)?;
        self.ready = false;
        Ok(())
    }
}

impl Renderer {
    pub fn generated_picture(&self) -> Option<ImageId> {
        let between = self.between.as_ref()?;
        between.shown.then_some(between.picture)
    }

    pub(super) fn offer_picture(&self, commands: &mut Commands<'_>) {
        if let Some(picture) = self.generated_picture() {
            commands.show_before(picture);
        }
    }

    pub(super) fn switch_generation(&mut self, gpu: &mut Gpu) -> Result<()> {
        let wanted = self.settings.generate_frames;
        if wanted == self.between.as_ref().is_some_and(|between| between.on) {
            return Ok(());
        }
        if let Err(error) = gpu.set_generation(wanted) {
            self.settings.generate_frames = false;
            return Err(error);
        }
        if !wanted {
            if let Some(between) = &mut self.between {
                between.ready = false;
                between.shown = false;
                between.on = false;
            }
            return Ok(());
        }
        match &mut self.between {
            Some(between) => {
                between.on = true;
                between.resize(gpu, self.output)
            }
            None => {
                self.between = Some(Between::new(gpu, self.output)?);
                Ok(())
            }
        }
    }

    pub(super) fn resize_generation(&mut self, gpu: &mut Gpu) -> Result<()> {
        match &mut self.between {
            Some(between) => between.resize(gpu, self.output),
            None => Ok(()),
        }
    }

    pub(super) fn keeps_pictures(&self) -> bool {
        self.settings.generate_frames
            && self.between.is_some()
            && self.settings.paper_white.is_none()
            && !self.composed
            && !self.headset
    }

    pub(super) fn prepare_generation(&mut self, gpu: &mut Gpu, data: &FrameData) -> Result<()> {
        let keeps = self.keeps_pictures();
        let (now, before) = self.history();
        let slot = gpu.frame_slot();
        let panel = self.overlay.filter(|_| self.overlay_visible);
        let Some(between) = &mut self.between else {
            return Ok(());
        };
        let previous = self
            .previous
            .filter(|_| keeps && between.ready && data.reset == 0);
        between.shown = previous.is_some() && gpu.may_generate();
        between.ready = keeps;
        if !keeps {
            return Ok(());
        }
        let address = gpu.address(between.data[slot])?;
        let header = size_of::<BetweenData>() as u64;
        if let Some(previous) = &previous {
            gpu.write(between.data[slot], header, bytes_of(previous))?;
        }
        let record = BetweenData {
            before: address + header,
            field: gpu.address(between.field)?,
            panel: panel.map_or([0; 2], |(_, size)| size),
            now: between.kept[now].slot(),
            old: between.kept[before].slot(),
            result: between.picture.slot(),
            spare: 0,
        };
        gpu.write(between.data[slot], 0, bytes_of(&record))?;
        between.address = address;
        Ok(())
    }

    pub(super) fn declare_generation(&self, declaring: &mut Declaring<'_>, data: &FrameData, frame: u64) {
        let Some(between) = self.between.as_ref().filter(|between| between.ready) else {
            return;
        };
        let (now, before) = self.history();
        let push = PushData {
            frame,
            source: between.address as u32,
            target: (between.address >> 32) as u32,
            ..PushData::zeroed()
        };
        let output = self.output.map(|side| side.div_ceil(8));
        declaring
            .compute("keep", Shader::Keep, push, output)
            .writes(Usage::Compute, &images([self.screen(), between.kept[now]]));
        if !between.shown {
            return;
        }
        let seen = images([
            self.targets.depth[now],
            self.targets.depth[before],
            self.targets.frame.motion,
        ]);
        let field = [Resource::Buffer(between.field)];
        let largest = [0, 1].map(|side| data.size[side].max(data.previous_size[side]).div_ceil(8));
        for step_size in [0, 1] {
            let push = PushData { step_size, ..push };
            declaring
                .compute("flow", Shader::Flow, push, largest)
                .reads(Usage::Compute, &seen)
                .writes(Usage::Compute, &field);
        }
        declaring
            .compute("between", Shader::Between, push, output)
            .reads(Usage::Compute, &seen)
            .reads(Usage::Compute, &field)
            .reads(Usage::Compute, &images(between.kept))
            .writes(Usage::Compute, &[image(between.picture)]);
    }
}
