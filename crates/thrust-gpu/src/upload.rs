use crate::device::Gpu;
use crate::failed;
use crate::resources::{Buffer, BufferId, BufferKind, Image, ImageDesc, ImageId, color_layer, color_range};
use ash::vk;
use thrust_core::{Error, Result};

impl Gpu {
    pub(crate) fn submit_once(&self, record: impl FnOnce(&ash::Device, vk::CommandBuffer)) -> Result<()> {
        let device = &self.context.device;
        let info = vk::CommandBufferAllocateInfo::default()
            .command_pool(self.transfer_pool)
            .command_buffer_count(1);
        let buffers =
            unsafe { device.allocate_command_buffers(&info) }.map_err(failed("allocate commands"))?;
        let sent = self.send_once(buffers[0], record);
        if sent.is_ok() {
            unsafe { device.queue_wait_idle(self.context.queue) }.map_err(failed("wait for queue"))?;
        }
        unsafe { device.free_command_buffers(self.transfer_pool, &buffers) };
        sent
    }

    fn send_once(
        &self,
        commands: vk::CommandBuffer,
        record: impl FnOnce(&ash::Device, vk::CommandBuffer),
    ) -> Result<()> {
        let device = &self.context.device;
        let begin = vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
        unsafe { device.begin_command_buffer(commands, &begin) }.map_err(failed("begin commands"))?;
        record(device, commands);
        unsafe { device.end_command_buffer(commands) }.map_err(failed("end commands"))?;
        let commands = [commands];
        let submit = [vk::SubmitInfo::default().command_buffers(&commands)];
        unsafe { device.queue_submit(self.context.queue, &submit, vk::Fence::null()) }
            .map_err(failed("submit"))
    }

    pub(crate) fn initialize_layout(&self, image: vk::Image, range: vk::ImageSubresourceRange) -> Result<()> {
        self.submit_once(|device, commands| {
            let barrier = [vk::ImageMemoryBarrier2::default()
                .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                .dst_access_mask(vk::AccessFlags2::MEMORY_WRITE)
                .old_layout(vk::ImageLayout::UNDEFINED)
                .new_layout(vk::ImageLayout::GENERAL)
                .image(image)
                .subresource_range(range)];
            let info = vk::DependencyInfo::default().image_memory_barriers(&barrier);
            unsafe { device.cmd_pipeline_barrier2(commands, &info) };
        })
    }

    pub fn create_buffer_with(&mut self, bytes: &[u8]) -> Result<BufferId> {
        let target = self.create_buffer(bytes.len() as u64, BufferKind::Device)?;
        if bytes.is_empty() {
            return Ok(target);
        }
        let filled = self.fill_buffer(target, bytes);
        if filled.is_err() {
            self.release_buffer(target)?;
        }
        filled.map(|()| target)
    }

    fn fill_buffer(&mut self, target: BufferId, bytes: &[u8]) -> Result<()> {
        let size = bytes.len() as u64;
        let raw = self.buffer(target)?.raw;
        let staging = Buffer::transient(&self.context, &mut self.memory, size, BufferKind::Upload)?;
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), staging.slice.mapped, bytes.len()) };
        let copied = self.submit_once(|device, commands| {
            let copy = [vk::BufferCopy::default().size(size)];
            unsafe { device.cmd_copy_buffer(commands, staging.raw, raw, &copy) };
        });
        staging.destroy(&self.context, &mut self.memory);
        copied
    }

    pub fn copy_buffer(&mut self, source: BufferId, target: BufferId, bytes: u64) -> Result<()> {
        let (from, to) = (self.buffer(source)?, self.buffer(target)?);
        if bytes == 0 || bytes > from.size.min(to.size) {
            return Err(Error::new("gpu.copy", "range is out of bounds"));
        }
        let (from, to) = (from.raw, to.raw);
        self.wait_idle()?;
        self.submit_once(|device, commands| {
            let copy = [vk::BufferCopy::default().size(bytes)];
            let host = [vk::MemoryBarrier2::default()
                .src_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
                .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS | vk::PipelineStageFlags2::HOST)
                .dst_access_mask(vk::AccessFlags2::MEMORY_READ | vk::AccessFlags2::HOST_READ)];
            let info = vk::DependencyInfo::default().memory_barriers(&host);
            unsafe {
                device.cmd_copy_buffer(commands, from, to, &copy);
                device.cmd_pipeline_barrier2(commands, &info);
            }
        })
    }

    pub fn create_picture(&mut self, desc: ImageDesc, data: &[u8]) -> Result<ImageId> {
        if data.len() != desc.bytes() {
            return Err(Error::new(
                "gpu.image_data",
                format!("{} bytes, expected {}", data.len(), desc.bytes()),
            ));
        }
        let size = data.len() as u64;
        let staging = Buffer::transient(&self.context, &mut self.memory, size, BufferKind::Upload)?;
        unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), staging.slice.mapped, data.len()) };
        let image = Image::target(&self.context, &mut self.memory, desc);
        let filled = image.and_then(|image| {
            let copied = self.submit_once(|device, commands| {
                prepare_images(device, commands, &image);
                copy_regions(device, commands, &image, staging.raw, 0);
            });
            if copied.is_err() {
                self.discard_image(&image);
            }
            copied.map(|()| image)
        });
        staging.destroy(&self.context, &mut self.memory);
        let image = filled?;
        let slot = self.stream.vacant_slot();
        self.add_image(image, slot)
    }

    pub fn upload<T>(&mut self, fill: impl FnOnce(&mut Self, &mut Uploader) -> Result<T>) -> Result<T> {
        let mut uploader = self.uploader()?;
        let filled = fill(self, &mut uploader);
        let sent = match &filled {
            Ok(_) => uploader.submit(self),
            Err(_) => Ok(()),
        };
        let idle = self.wait_idle();
        uploader.release(self);
        let filled = filled?;
        sent.and(idle).map(|()| filled)
    }

    fn uploader(&mut self) -> Result<Uploader> {
        let first = self.stage()?;
        let second = match self.stage() {
            Ok(second) => second,
            Err(error) => {
                first.release(self);
                return Err(error);
            }
        };
        let uploader = Uploader {
            stages: [first, second],
            current: 0,
            used: 0,
            submitted: [false; 2],
        };
        match uploader.begin(self) {
            Ok(()) => Ok(uploader),
            Err(error) => {
                uploader.release(self);
                Err(error)
            }
        }
    }

    fn stage(&mut self) -> Result<Stage> {
        let size = STAGE_BYTES as u64;
        let mut stage = Stage {
            buffer: Buffer::transient(&self.context, &mut self.memory, size, BufferKind::Upload)?,
            commands: vk::CommandBuffer::null(),
            fence: vk::Fence::null(),
        };
        match stage.fill(self) {
            Ok(()) => Ok(stage),
            Err(error) => {
                stage.release(self);
                Err(error)
            }
        }
    }
}

pub(crate) fn prepare_images(device: &ash::Device, commands: vk::CommandBuffer, image: &Image) {
    let barrier = [vk::ImageMemoryBarrier2::default()
        .dst_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
        .dst_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
        .old_layout(vk::ImageLayout::UNDEFINED)
        .new_layout(vk::ImageLayout::GENERAL)
        .image(image.raw)
        .subresource_range(color_range(0, image.desc.mips))];
    let info = vk::DependencyInfo::default().image_memory_barriers(&barrier);
    unsafe { device.cmd_pipeline_barrier2(commands, &info) };
}

pub(crate) fn copy_regions(
    device: &ash::Device,
    commands: vk::CommandBuffer,
    image: &Image,
    source: vk::Buffer,
    mut offset: u64,
) {
    let desc = image.desc;
    for mip in 0..desc.mips {
        let (width, height) = ((desc.width >> mip).max(1), (desc.height >> mip).max(1));
        let region = [vk::BufferImageCopy::default()
            .buffer_offset(offset)
            .image_subresource(color_layer(mip))
            .image_extent(vk::Extent3D {
                width,
                height,
                depth: 1,
            })];
        let general = vk::ImageLayout::GENERAL;
        unsafe { device.cmd_copy_buffer_to_image(commands, source, image.raw, general, &region) };
        offset += desc.format.mip_bytes(width, height) as u64;
    }
}

const STAGE_BYTES: usize = 32 << 20;
const STAGE_ALIGNMENT: usize = 16;

struct Stage {
    buffer: Buffer,
    commands: vk::CommandBuffer,
    fence: vk::Fence,
}

impl Stage {
    fn fill(&mut self, gpu: &Gpu) -> Result<()> {
        let device = &gpu.context.device;
        let info = vk::CommandBufferAllocateInfo::default()
            .command_pool(gpu.transfer_pool)
            .command_buffer_count(1);
        self.commands =
            unsafe { device.allocate_command_buffers(&info) }.map_err(failed("allocate commands"))?[0];
        self.fence = unsafe { device.create_fence(&vk::FenceCreateInfo::default(), None) }
            .map_err(failed("create fence"))?;
        Ok(())
    }

    fn release(&self, gpu: &mut Gpu) {
        unsafe {
            let device = &gpu.context.device;
            device.destroy_fence(self.fence, None);
            device.free_command_buffers(gpu.transfer_pool, &[self.commands]);
        }
        self.buffer.destroy(&gpu.context, &mut gpu.memory);
    }
}

pub struct Uploader {
    stages: [Stage; 2],
    current: usize,
    used: usize,
    submitted: [bool; 2],
}

impl Uploader {
    pub fn buffer(&mut self, gpu: &mut Gpu, parts: &[&[u8]]) -> Result<BufferId> {
        let size: usize = parts.iter().map(|part| part.len()).sum();
        let id = gpu.create_buffer(size as u64, BufferKind::Device)?;
        let raw = gpu.buffer(id)?.raw;
        let mut target = 0;
        for part in parts {
            let mut rest = *part;
            while !rest.is_empty() {
                if self.used + STAGE_ALIGNMENT > STAGE_BYTES {
                    self.flip(gpu)?;
                }
                let (now, later) = rest.split_at(rest.len().min(STAGE_BYTES - self.used));
                let source = self.write(now);
                let copy = [vk::BufferCopy::default()
                    .src_offset(source)
                    .dst_offset(target)
                    .size(now.len() as u64)];
                let stage = &self.stages[self.current];
                let device = &gpu.context.device;
                unsafe { device.cmd_copy_buffer(stage.commands, stage.buffer.raw, raw, &copy) };
                target += now.len() as u64;
                rest = later;
            }
        }
        Ok(id)
    }

    pub fn image(&mut self, gpu: &mut Gpu, desc: ImageDesc, data: &[u8]) -> Result<ImageId> {
        let expected = desc.bytes();
        let banded = desc.mips == 1 && !desc.format.compressed();
        if data.len() != expected || expected > STAGE_BYTES && !banded {
            return Err(Error::new(
                "gpu.image_data",
                format!("{} bytes, expected {expected}", data.len()),
            ));
        }
        let image = Image::new(&gpu.context, &mut gpu.memory, desc)?;
        let id = gpu.add_scoped_image(image)?;
        if expected > STAGE_BYTES {
            return self.bands(gpu, id, data);
        }
        if self.used + expected > STAGE_BYTES {
            self.flip(gpu)?;
        }
        let source = self.write(data);
        let stage = &self.stages[self.current];
        let image = &gpu.images[id.0 as usize];
        prepare_images(&gpu.context.device, stage.commands, image);
        copy_regions(
            &gpu.context.device,
            stage.commands,
            image,
            stage.buffer.raw,
            source,
        );
        Ok(id)
    }

    fn bands(&mut self, gpu: &mut Gpu, id: ImageId, data: &[u8]) -> Result<ImageId> {
        let desc = gpu.images[id.0 as usize].desc;
        let row = desc.format.mip_bytes(desc.width, 1);
        let rows = STAGE_BYTES / row;
        for (index, band) in data.chunks(rows * row).enumerate() {
            if self.used + band.len() > STAGE_BYTES {
                self.flip(gpu)?;
            }
            let source = self.write(band);
            let stage = &self.stages[self.current];
            let image = &gpu.images[id.0 as usize];
            if index == 0 {
                prepare_images(&gpu.context.device, stage.commands, image);
            }
            let region = [vk::BufferImageCopy::default()
                .buffer_offset(source)
                .image_subresource(color_layer(0))
                .image_offset(vk::Offset3D {
                    x: 0,
                    y: (index * rows) as i32,
                    z: 0,
                })
                .image_extent(vk::Extent3D {
                    width: desc.width,
                    height: (band.len() / row) as u32,
                    depth: 1,
                })];
            let (device, general) = (&gpu.context.device, vk::ImageLayout::GENERAL);
            unsafe {
                device.cmd_copy_buffer_to_image(
                    stage.commands,
                    stage.buffer.raw,
                    image.raw,
                    general,
                    &region,
                );
            }
        }
        Ok(id)
    }

    fn release(self, gpu: &mut Gpu) {
        for stage in &self.stages {
            stage.release(gpu);
        }
    }

    fn write(&mut self, bytes: &[u8]) -> u64 {
        let offset = self.used;
        unsafe {
            let target = self.stages[self.current].buffer.slice.mapped.add(offset);
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
        }
        self.used = (offset + bytes.len()).next_multiple_of(STAGE_ALIGNMENT);
        offset as u64
    }

    fn begin(&self, gpu: &Gpu) -> Result<()> {
        let info = vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
        unsafe {
            gpu.context
                .device
                .begin_command_buffer(self.stages[self.current].commands, &info)
        }
        .map_err(failed("begin commands"))
    }

    fn submit(&mut self, gpu: &Gpu) -> Result<()> {
        let stage = &self.stages[self.current];
        let device = &gpu.context.device;
        unsafe { device.end_command_buffer(stage.commands) }.map_err(failed("end commands"))?;
        let commands = [stage.commands];
        let submit = [vk::SubmitInfo::default().command_buffers(&commands)];
        unsafe { device.queue_submit(gpu.context.queue, &submit, stage.fence) }.map_err(failed("submit"))?;
        self.submitted[self.current] = true;
        Ok(())
    }

    fn flip(&mut self, gpu: &Gpu) -> Result<()> {
        self.submit(gpu)?;
        self.current ^= 1;
        self.used = 0;
        if std::mem::take(&mut self.submitted[self.current]) {
            let fences = [self.stages[self.current].fence];
            let device = &gpu.context.device;
            unsafe {
                device
                    .wait_for_fences(&fences, true, u64::MAX)
                    .map_err(failed("wait for upload"))?;
                device.reset_fences(&fences).map_err(failed("reset fence"))?;
                let flags = vk::CommandBufferResetFlags::empty();
                device
                    .reset_command_buffer(self.stages[self.current].commands, flags)
                    .map_err(failed("reset commands"))?;
            }
        }
        self.begin(gpu)
    }
}
