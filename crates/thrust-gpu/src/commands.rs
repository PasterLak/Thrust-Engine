use crate::device::{FrameSlot, Gpu, MAX_PASSES, PUSH_BYTES, PipelineId};
use crate::failed;
use crate::resources::{BufferId, ImageId, color_layer, color_range};
use crate::swapchain::{Pacing, Swapchain, wide_range_format};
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
        let device = &self.context.device;
        let slot = &self.frames[self.frame];
        unsafe { device.wait_for_fences(&[slot.fence], true, u64::MAX) }.map_err(failed("wait for frame"))?;
        let mut passes = slot.passes.borrow_mut();
        timings.clear();
        let count = passes.len() * 2;
        if count > 0 {
            let mut ticks = [0u64; MAX_PASSES as usize * 2];
            let flags = vk::QueryResultFlags::TYPE_64;
            unsafe { device.get_query_pool_results(slot.queries, 0, &mut ticks[..count], flags) }
                .map_err(failed("read timestamps"))?;
            let period = self.context.timestamp_period / 1e6;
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
        for point in points {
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
            Groups::Indirect(buffer, _) => self.gpu.buffer(buffer)?.raw,
        };
        let (pipeline, layout) = (self.gpu.pipelines[pass.pipeline.0 as usize], self.gpu.layout);
        self.timed(pass.name, |device, raw| unsafe {
            device.cmd_bind_pipeline(raw, vk::PipelineBindPoint::COMPUTE, pipeline);
            device.cmd_push_constants(raw, layout, stages, 0, pass.push);
            match pass.groups {
                Groups::Count([x, y]) => device.cmd_dispatch(raw, x, y, 1),
                Groups::Indirect(_, offset) => device.cmd_dispatch_indirect(raw, indirect, offset),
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

    pub fn submit(self) -> Result<()> {
        let slot = &self.gpu.frames[self.gpu.frame];
        let (device, fence) = (&self.gpu.context.device, slot.fence);
        unsafe { device.end_command_buffer(self.raw) }.map_err(failed("end commands"))?;
        let raw = [self.raw];
        let submit = [vk::SubmitInfo::default().command_buffers(&raw)];
        unsafe {
            device.reset_fences(&[fence]).map_err(failed("reset fence"))?;
            device
                .queue_submit(self.gpu.context.queue, &submit, fence)
                .map_err(failed("submit frame"))?;
        }
        self.gpu.frame = (self.gpu.frame + 1) % self.gpu.frames.len();
        Ok(())
    }

    pub fn submit_and_present(self, source: ImageId, size: [u32; 2]) -> Result<()> {
        if size.contains(&0) {
            return self.submit();
        }
        let desc = self.gpu.images[source.0 as usize].desc;
        let picture = [desc.width, desc.height];
        let acquired = self.gpu.frames[self.gpu.frame].acquired;
        self.gpu.ensure_swapchain(size, picture)?;
        let mut index = self.gpu.acquire(acquired)?;
        if index.is_none() {
            self.gpu.recreate_swapchain(size, picture)?;
            index = self.gpu.acquire(acquired)?;
        }
        let Some(index) = index else { return self.submit() };
        self.full_barrier();
        let Some(swapchain) = &self.gpu.swapchain else {
            return self.submit();
        };
        let (target, extent) = (swapchain.images[index as usize], swapchain.extent);
        let rendered = swapchain.rendered[index as usize];
        self.timed("screen", |_, _| self.blit_to_screen(source, target, extent));
        let gpu = self.gpu;
        let device = &gpu.context.device;
        let fence = gpu.frames[gpu.frame].fence;
        unsafe { device.end_command_buffer(self.raw) }.map_err(failed("end commands"))?;
        let (raw, waits, signals) = ([self.raw], [acquired], [rendered]);
        let submit = [vk::SubmitInfo::default()
            .command_buffers(&raw)
            .wait_semaphores(&waits)
            .wait_dst_stage_mask(&[vk::PipelineStageFlags::TRANSFER])
            .signal_semaphores(&signals)];
        unsafe {
            device.reset_fences(&[fence]).map_err(failed("reset fence"))?;
            device
                .queue_submit(gpu.context.queue, &submit, fence)
                .map_err(failed("submit frame"))?;
        }
        gpu.frame = (gpu.frame + 1) % gpu.frames.len();
        let healthy = match &gpu.swapchain {
            Some(swapchain) => swapchain.present(gpu.context.queue, index)?,
            None => true,
        };
        if !healthy {
            gpu.recreate_swapchain(size, picture)?;
        }
        Ok(())
    }

    fn blit_to_screen(&self, source: ImageId, target: vk::Image, extent: vk::Extent2D) {
        let image = &self.gpu.images[source.0 as usize];
        let device = &self.gpu.context.device;
        let transition = |old, new, source_access, target_stage, target_access| {
            let barrier = [vk::ImageMemoryBarrier2::default()
                .src_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
                .src_access_mask(source_access)
                .dst_stage_mask(target_stage)
                .dst_access_mask(target_access)
                .old_layout(old)
                .new_layout(new)
                .image(target)
                .subresource_range(color_range(0, 1))];
            let info = vk::DependencyInfo::default().image_memory_barriers(&barrier);
            unsafe { device.cmd_pipeline_barrier2(self.raw, &info) };
        };
        let corner = |width: u32, height: u32| vk::Offset3D {
            x: width as i32,
            y: height as i32,
            z: 1,
        };
        let region = [vk::ImageBlit::default()
            .src_subresource(color_layer(0))
            .src_offsets([
                vk::Offset3D::default(),
                corner(image.desc.width, image.desc.height),
            ])
            .dst_subresource(color_layer(0))
            .dst_offsets([vk::Offset3D::default(), corner(extent.width, extent.height)])];
        let ready = vk::ImageLayout::TRANSFER_DST_OPTIMAL;
        let write = vk::AccessFlags2::TRANSFER_WRITE;
        let none = vk::AccessFlags2::NONE;
        transition(
            vk::ImageLayout::UNDEFINED,
            ready,
            none,
            vk::PipelineStageFlags2::ALL_TRANSFER,
            write,
        );
        unsafe {
            let general = vk::ImageLayout::GENERAL;
            device.cmd_blit_image(
                self.raw,
                image.raw,
                general,
                target,
                ready,
                &region,
                vk::Filter::LINEAR,
            );
        }
        transition(
            ready,
            vk::ImageLayout::PRESENT_SRC_KHR,
            write,
            vk::PipelineStageFlags2::NONE,
            none,
        );
    }
}

impl Gpu {
    fn acquire(&self, signal: vk::Semaphore) -> Result<Option<u32>> {
        self.swapchain
            .as_ref()
            .map_or(Ok(None), |swapchain| swapchain.acquire(signal))
    }

    pub fn set_wide_range(&mut self, wanted: bool) -> Result<bool> {
        let granted = wanted && wide_range_format(&self.context)?.is_some();
        if granted != self.wide_range {
            self.wide_range = granted;
            if let Some(chain) = &self.swapchain {
                let (size, picture) = chain.sizes();
                self.recreate_swapchain(size, picture)?;
            }
        }
        Ok(granted)
    }

    pub fn set_pacing(&mut self, pacing: Pacing) -> Result<()> {
        if pacing == self.pacing {
            return Ok(());
        }
        self.pacing = pacing;
        match self.swapchain.as_ref().map(Swapchain::sizes) {
            Some((window, picture)) => self.recreate_swapchain(window, picture),
            None => Ok(()),
        }
    }

    fn ensure_swapchain(&mut self, size: [u32; 2], picture: [u32; 2]) -> Result<()> {
        let fits = self
            .swapchain
            .as_ref()
            .is_some_and(|chain| chain.fits(size, picture));
        if fits {
            Ok(())
        } else {
            self.recreate_swapchain(size, picture)
        }
    }

    fn recreate_swapchain(&mut self, size: [u32; 2], picture: [u32; 2]) -> Result<()> {
        self.wait_idle()?;
        let old = self.swapchain.take();
        let new = Swapchain::new(
            &self.context,
            [size, picture],
            old.as_ref(),
            self.wide_range,
            self.pacing,
        )?;
        if let Some(old) = old {
            old.destroy(&self.context);
        }
        self.swapchain = Some(new);
        Ok(())
    }
}
