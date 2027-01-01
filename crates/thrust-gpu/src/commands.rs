use crate::device::{Gpu, MAX_PASSES, PUSH_BYTES, PipelineId};
use crate::failed;
use crate::foundation::FrameSlot;
use crate::resources::{BufferId, ImageId, color_layer};
use ash::vk;
use thrust_core::bytemuck::{Pod, bytes_of};
use thrust_core::{Error, Result};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Resource {
    Image(ImageId),
    Buffer(BufferId),
    Vertices,
    Shapes,
    Scene,
}

#[derive(Clone, Copy)]
pub enum Groups {
    Count([u32; 2]),
    Indirect(BufferId, u64),
    Rays([u32; 2]),
}

impl From<[u32; 2]> for Groups {
    fn from(count: [u32; 2]) -> Self {
        Self::Count(count)
    }
}

pub struct Dispatch<'a> {
    pub name: &'static str,
    pub pipeline: PipelineId,
    pub push: &'a [u8],
    pub groups: Groups,
}

#[derive(Clone, Copy, Debug)]
pub struct PassTiming {
    pub name: &'static str,
    pub milliseconds: f32,
}

pub struct Commands<'a> {
    pub(crate) gpu: &'a mut Gpu,
    pub(crate) raw: vk::CommandBuffer,
}

impl Gpu {
    pub fn frame_slot(&self) -> usize {
        self.frame
    }

    pub fn wait_frame(&mut self, timings: &mut Vec<PassTiming>) -> Result<()> {
        self.await_slot()?;
        let device = &self.context.device;
        let slot = &self.frames[self.frame];
        let mut passes = slot.passes.borrow_mut();
        timings.clear();
        let count = passes.len() * 2;
        if count > 0 {
            let mut ticks = [0u64; MAX_PASSES as usize * 2];
            let flags = vk::QueryResultFlags::TYPE_64;
            unsafe { device.get_query_pool_results(slot.queries, 0, &mut ticks[..count], flags) }
                .map_err(failed("read timestamps"))?;
            let period = self.context.timestamp_period / 1e6;
            self.pacer.note_ticks(&ticks[..count], period);
            timings.extend(
                passes
                    .iter()
                    .zip(ticks.as_chunks::<2>().0)
                    .map(|(name, pair)| PassTiming {
                        name,
                        milliseconds: pair[1].saturating_sub(pair[0]) as f32 * period,
                    }),
            );
            passes.clear();
        }
        drop(passes);
        self.release_retired();
        Ok(())
    }

    pub fn begin_frame(&mut self) -> Result<Commands<'_>> {
        let device = &self.context.device;
        let slot = &self.frames[self.frame];
        let raw = slot.commands;
        unsafe { device.reset_command_pool(slot.pool, vk::CommandPoolResetFlags::empty()) }
            .map_err(failed("reset commands"))?;
        unsafe { device.reset_query_pool(slot.queries, 0, MAX_PASSES * 2) };
        let begin = vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
        unsafe {
            device
                .begin_command_buffer(raw, &begin)
                .map_err(failed("begin commands"))?;
        }
        let commands = Commands { gpu: self, raw };
        commands.bind_resources();
        commands.full_barrier();
        Ok(commands)
    }
}

impl FrameSlot {
    pub fn time(
        &self,
        device: &ash::Device,
        raw: vk::CommandBuffer,
        name: &'static str,
        record: impl FnOnce(vk::CommandBuffer),
    ) {
        let mut passes = self.passes.borrow_mut();
        let query = passes.len() as u32 * 2;
        let fits = query + 1 < MAX_PASSES * 2;
        let stage = vk::PipelineStageFlags2::ALL_COMMANDS;
        if fits {
            passes.push(name);
            unsafe { device.cmd_write_timestamp2(raw, stage, self.queries, query) };
        }
        record(raw);
        if fits {
            unsafe { device.cmd_write_timestamp2(raw, stage, self.queries, query + 1) };
        }
    }
}

impl Commands<'_> {
    pub fn frame_slot(&self) -> usize {
        self.gpu.frame
    }

    pub(crate) fn bind_resources(&self) {
        let gpu = &self.gpu;
        let points = [vk::PipelineBindPoint::COMPUTE, vk::PipelineBindPoint::GRAPHICS];
        let launch = gpu
            .context
            .launch
            .as_ref()
            .map(|_| vk::PipelineBindPoint::RAY_TRACING_KHR);
        for point in points.into_iter().chain(launch) {
            let device = &gpu.context.device;
            unsafe { device.cmd_bind_descriptor_sets(self.raw, point, gpu.layout, 0, &[gpu.set], &[]) };
        }
    }

    pub(crate) fn full_barrier(&self) {
        let stages = vk::PipelineStageFlags2::ALL_COMMANDS;
        let access = vk::AccessFlags2::MEMORY_WRITE | vk::AccessFlags2::MEMORY_READ;
        let barrier = [vk::MemoryBarrier2::default()
            .src_stage_mask(stages)
            .src_access_mask(vk::AccessFlags2::MEMORY_WRITE)
            .dst_stage_mask(stages)
            .dst_access_mask(access)];
        let info = vk::DependencyInfo::default().memory_barriers(&barrier);
        unsafe { self.gpu.context.device.cmd_pipeline_barrier2(self.raw, &info) };
    }

    pub(crate) fn timed(&self, name: &'static str, record: impl FnOnce(&ash::Device, vk::CommandBuffer)) {
        let device = &self.gpu.context.device;
        self.gpu.frames[self.gpu.frame].time(device, self.raw, name, |raw| record(device, raw));
    }

    pub fn dispatch(&mut self, pass: &Dispatch<'_>) -> Result<()> {
        if pass.push.len() > PUSH_BYTES as usize {
            return Err(Error::new(
                "gpu.push_size",
                format!("{}: {} bytes", pass.name, pass.push.len()),
            ));
        }
        let stages = self.gpu.context.shader_stages();
        let indirect = match pass.groups {
            Groups::Count(_) => vk::Buffer::null(),
            Groups::Rays(size) => return self.launch(pass.name, pass.pipeline, pass.push, size),
            Groups::Indirect(buffer, _) => self.gpu.buffer(buffer)?.raw,
        };
        let (pipeline, layout) = (self.gpu.pipelines[pass.pipeline.0 as usize], self.gpu.layout);
        self.timed(pass.name, |device, raw| unsafe {
            device.cmd_bind_pipeline(raw, vk::PipelineBindPoint::COMPUTE, pipeline);
            device.cmd_push_constants(raw, layout, stages, 0, pass.push);
            match pass.groups {
                Groups::Count([x, y]) => device.cmd_dispatch(raw, x, y, 1),
                Groups::Indirect(_, offset) => device.cmd_dispatch_indirect(raw, indirect, offset),
                Groups::Rays(_) => {}
            }
        });
        Ok(())
    }

    pub fn dispatch_each<P: Pod>(
        &mut self,
        name: &'static str,
        pipeline: PipelineId,
        jobs: impl Iterator<Item = (P, [u32; 2])>,
    ) {
        const { assert!(size_of::<P>() <= PUSH_BYTES as usize) };
        let stages = self.gpu.context.shader_stages();
        let (pipeline, layout) = (self.gpu.pipelines[pipeline.0 as usize], self.gpu.layout);
        self.timed(name, |device, raw| unsafe {
            device.cmd_bind_pipeline(raw, vk::PipelineBindPoint::COMPUTE, pipeline);
            for (push, groups) in jobs {
                device.cmd_push_constants(raw, layout, stages, 0, bytes_of(&push));
                device.cmd_dispatch(raw, groups[0], groups[1], 1);
            }
        });
    }

    pub fn generate_mips(&mut self, name: &'static str, image: ImageId) {
        let (raw_image, desc) = {
            let image = &self.gpu.images[image.0 as usize];
            (image.raw, image.desc)
        };
        self.timed(name, |device, raw| {
            for mip in 1..desc.mips {
                let corner = |mip: u32| vk::Offset3D {
                    x: (desc.width >> mip).max(1) as i32,
                    y: (desc.height >> mip).max(1) as i32,
                    z: 1,
                };
                let region = [vk::ImageBlit::default()
                    .src_subresource(color_layer(mip - 1))
                    .src_offsets([vk::Offset3D::default(), corner(mip - 1)])
                    .dst_subresource(color_layer(mip))
                    .dst_offsets([vk::Offset3D::default(), corner(mip)])];
                let general = vk::ImageLayout::GENERAL;
                let barrier = [vk::MemoryBarrier2::default()
                    .src_stage_mask(vk::PipelineStageFlags2::BLIT)
                    .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                    .dst_stage_mask(vk::PipelineStageFlags2::BLIT)
                    .dst_access_mask(vk::AccessFlags2::TRANSFER_READ)];
                let info = vk::DependencyInfo::default().memory_barriers(&barrier);
                unsafe {
                    device.cmd_blit_image(
                        raw,
                        raw_image,
                        general,
                        raw_image,
                        general,
                        &region,
                        vk::Filter::LINEAR,
                    );
                    device.cmd_pipeline_barrier2(raw, &info);
                }
            }
        });
    }

    pub fn copy_to_buffer(&mut self, image: ImageId, buffer: BufferId) -> Result<()> {
        self.full_barrier();
        let source = &self.gpu.images[image.0 as usize];
        let target = self.gpu.buffer(buffer)?.raw;
        let extent = vk::Extent3D {
            width: source.desc.width,
            height: source.desc.height,
            depth: 1,
        };
        let region = [vk::BufferImageCopy::default()
            .image_subresource(color_layer(0))
            .image_extent(extent)];
        let host = [vk::MemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
            .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
            .dst_stage_mask(vk::PipelineStageFlags2::HOST)
            .dst_access_mask(vk::AccessFlags2::HOST_READ)];
        let device = &self.gpu.context.device;
        unsafe {
            device.cmd_copy_image_to_buffer(self.raw, source.raw, vk::ImageLayout::GENERAL, target, &region);
            device.cmd_pipeline_barrier2(self.raw, &vk::DependencyInfo::default().memory_barriers(&host));
        }
        Ok(())
    }

    pub fn show_before(&mut self, generated: ImageId) {
        self.gpu.pacer.generated = Some(generated);
    }

    pub fn submit(self) -> Result<()> {
        self.gpu.pacer.generated = None;
        let bound = [self.gpu.take_bound().unwrap_or_default()];
        let slot = &self.gpu.frames[self.gpu.frame];
        let (device, fence) = (&self.gpu.context.device, slot.fence);
        unsafe { device.end_command_buffer(self.raw) }.map_err(failed("end commands"))?;
        let raw = [self.raw];
        let mut submit = vk::SubmitInfo::default().command_buffers(&raw);
        if bound[0] != vk::Semaphore::null() {
            submit = submit
                .wait_semaphores(&bound)
                .wait_dst_stage_mask(&[vk::PipelineStageFlags::ALL_COMMANDS]);
        }
        unsafe {
            device.reset_fences(&[fence]).map_err(failed("reset fence"))?;
            device
                .queue_submit(self.gpu.context.queue, &[submit], fence)
                .map_err(self.gpu.refused("submit frame"))?;
        }
        self.gpu.frame = (self.gpu.frame + 1) % self.gpu.frames.len();
        Ok(())
    }
}
