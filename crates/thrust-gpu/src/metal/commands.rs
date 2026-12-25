use crate::metal::device::Gpu;
use crate::metal::images::{ORIGIN, extent};
use crate::metal::missing;
use crate::metal::recorder::Recorder;
use crate::types::{
    BufferId, Dispatch, FRAMES, Groups, ImageId, PUSH_BYTES, PassTiming, PipelineId, UsageSet,
};
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBlitCommandEncoder, MTLCommandBuffer, MTLCommandBufferDescriptor, MTLCommandBufferErrorOption,
    MTLCommandEncoder, MTLCommandQueue, MTLComputeCommandEncoder, MTLRenderCommandEncoder, MTLSize,
};
use std::ptr::NonNull;
use thrust_core::bytemuck::{Pod, bytes_of};
use thrust_core::{Error, Result};

pub(crate) const PUSH_SLOT: usize = 1;

pub struct Commands<'a> {
    pub(crate) gpu: &'a mut Gpu,
    pub(crate) record: Recorder,
    timing: Option<usize>,
}

fn groups([x, y]: [u32; 2]) -> MTLSize {
    extent(x, y)
}

fn set_push(encoder: &ProtocolObject<dyn MTLComputeCommandEncoder>, bytes: &[u8]) {
    let mut push = [0u8; PUSH_BYTES as usize];
    push[..bytes.len()].copy_from_slice(bytes);
    unsafe { encoder.setBytes_length_atIndex(NonNull::from(&push).cast(), push.len(), PUSH_SLOT) };
}

impl Gpu {
    pub fn frame_slot(&self) -> usize {
        self.frame
    }

    pub fn wait_frame(&mut self, timings: &mut Vec<PassTiming>) -> Result<()> {
        timings.clear();
        let slot = &mut self.frames[self.frame];
        slot.ring.rewind();
        if let Some(commands) = slot.commands.take() {
            self.finish(&commands)?;
            let whole = commands.GPUEndTime() - commands.GPUStartTime();
            let timer = &mut self.frames[self.frame].timer;
            timer.read(whole, timings);
        }
        self.release_retired();
        Ok(())
    }

    pub(crate) fn recorder(&self) -> Result<Recorder> {
        let commands = if self.watched {
            let info = MTLCommandBufferDescriptor::new();
            info.setErrorOptions(MTLCommandBufferErrorOption::EncoderExecutionStatus);
            self.queue.commandBufferWithDescriptor(&info)
        } else {
            self.queue.commandBuffer()
        };
        let commands = commands.ok_or_else(missing("a command buffer"))?;
        Ok(Recorder::new(
            commands,
            self.fence.clone(),
            self.residency.clone(),
        ))
    }

    pub fn begin_frame(&mut self) -> Result<Commands<'_>> {
        let record = self.recorder()?;
        self.frames[self.frame].timer.names.clear();
        Ok(Commands {
            gpu: self,
            record,
            timing: None,
        })
    }

    pub(crate) fn commit(&self, record: &mut Recorder) {
        record.end();
        self.residency.settle();
        record.commands.commit();
        *self.last.borrow_mut() = Some(record.commands.clone());
    }

    pub(crate) fn submit_once(&self, encode: impl FnOnce(&mut Recorder) -> Result<()>) -> Result<()> {
        let mut record = self.recorder()?;
        encode(&mut record)?;
        self.commit(&mut record);
        self.wait_idle()
    }
}

impl Commands<'_> {
    pub fn frame_slot(&self) -> usize {
        self.gpu.frame
    }

    pub(crate) fn start(&mut self, name: &'static str) {
        let timer = &mut self.gpu.frames[self.gpu.frame].timer;
        self.timing = timer.open(name);
        if self.gpu.watched {
            self.record.label(name);
        }
        self.sample(0);
    }

    pub(crate) fn stop(&mut self) {
        self.sample(1);
        self.timing = None;
        if self.gpu.watched {
            self.record.end();
        }
    }

    pub(crate) fn start_drawing(
        &mut self,
        name: &'static str,
        encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
    ) {
        let timer = &mut self.gpu.frames[self.gpu.frame].timer;
        self.timing = timer.open(name);
        if self.gpu.watched {
            encoder.setLabel(Some(&NSString::from_str(name)));
        }
        self.sample_drawing(encoder, 0);
    }

    pub(crate) fn stop_drawing(&mut self, encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>) {
        self.sample_drawing(encoder, 1);
        self.timing = None;
    }

    fn sample_drawing(&self, encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>, side: usize) {
        let timer = &self.gpu.frames[self.gpu.frame].timer;
        if let (Some(index), Some(samples)) = (self.timing, &timer.samples) {
            unsafe {
                encoder.sampleCountersInBuffer_atSampleIndex_withBarrier(samples, index + side, false);
            }
        }
    }

    fn sample(&self, side: usize) {
        let timer = &self.gpu.frames[self.gpu.frame].timer;
        if let (Some(index), Some(samples)) = (self.timing, &timer.samples) {
            self.record.sample(samples, index + side);
        }
    }

    pub fn settle(&mut self) {
        self.record.barrier();
    }

    pub fn synchronize(&mut self, _: UsageSet, _: UsageSet, _: impl Iterator<Item = ImageId>) {
        self.record.barrier();
    }

    pub fn dispatch(&mut self, pass: &Dispatch<'_>) -> Result<()> {
        if pass.push.len() > PUSH_BYTES as usize {
            return Err(Error::new(
                "gpu.push_size",
                format!("{}: {} bytes", pass.name, pass.push.len()),
            ));
        }
        let encoder = self.record.compute(&self.gpu.table)?;
        self.start(pass.name);
        let pipeline = self.gpu.pipelines[pass.pipeline.0 as usize].computing()?;
        encoder.setComputePipelineState(&pipeline.raw);
        set_push(&encoder, pass.push);
        match pass.groups {
            Groups::Count(count) if count.contains(&0) => {}
            Groups::Count(count) => {
                encoder.dispatchThreadgroups_threadsPerThreadgroup(groups(count), pipeline.group);
            }
            Groups::Indirect(buffer, offset) => unsafe {
                encoder.dispatchThreadgroupsWithIndirectBuffer_indirectBufferOffset_threadsPerThreadgroup(
                    &self.gpu.buffer(buffer)?.raw,
                    offset as usize,
                    pipeline.group,
                );
            },
        }
        self.stop();
        Ok(())
    }

    pub fn dispatch_each<P: Pod>(
        &mut self,
        name: &'static str,
        pipeline: PipelineId,
        jobs: impl Iterator<Item = (P, [u32; 2])>,
    ) {
        const { assert!(size_of::<P>() <= PUSH_BYTES as usize) };
        let Ok(encoder) = self.record.compute(&self.gpu.table) else {
            return;
        };
        self.start(name);
        let Ok(pipeline) = self.gpu.pipelines[pipeline.0 as usize].computing() else {
            return;
        };
        encoder.setComputePipelineState(&pipeline.raw);
        for (push, count) in jobs.filter(|(_, count)| !count.contains(&0)) {
            set_push(&encoder, bytes_of(&push));
            encoder.dispatchThreadgroups_threadsPerThreadgroup(groups(count), pipeline.group);
        }
        self.stop();
    }

    pub fn generate_mips(&mut self, name: &'static str, image: ImageId) {
        if self.gpu.images[image.0 as usize].desc.mips < 2 {
            return;
        }
        let Ok(encoder) = self.record.blit() else { return };
        self.start(name);
        if let Some(raw) = &self.gpu.images[image.0 as usize].raw {
            encoder.generateMipmapsForTexture(raw);
        }
        self.stop();
    }

    pub fn copy_to_buffer(&mut self, image: ImageId, buffer: BufferId) -> Result<()> {
        self.record.barrier();
        let image = &self.gpu.images[image.0 as usize];
        let target = &self.gpu.buffer(buffer)?.raw;
        let (width, height) = (image.desc.width, image.desc.height);
        let format = image.desc.format;
        let encoder = self.record.blit()?;
        unsafe {
            encoder.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage(
                image.raw()?, 0, 0, ORIGIN, extent(width, height), target, 0, format.row_bytes(width), format.mip_bytes(width, height),
            );
        }
        Ok(())
    }

    pub fn submit(mut self) -> Result<()> {
        self.gpu.commit(&mut self.record);
        let slot = self.gpu.frame;
        self.gpu.frames[slot].commands = Some(self.record.commands.clone());
        self.gpu.frame = (slot + 1) % FRAMES;
        Ok(())
    }

    pub fn submit_and_present(mut self, source: ImageId, size: [u32; 2]) -> Result<()> {
        self.record.end();
        if let Some(screen) = &self.gpu.screen
            && !size.contains(&0)
        {
            screen.show(&self.record, self.gpu.images[source.0 as usize].raw()?, size)?;
        }
        self.submit()
    }
}
