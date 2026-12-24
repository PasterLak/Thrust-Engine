use crate::ranges::Ranges;
use crate::types::{BufferId, FRAMES, ImageDesc, ImageId, ImageUpload};
use crate::vulkan::commands::Commands;
use crate::vulkan::context::Context;
use crate::vulkan::device::Gpu;
use crate::vulkan::memory::{Memory, Slice};
use crate::vulkan::resources::Image;
use crate::vulkan::upload::{copy_regions, prepare_images};
use ash::vk;
use thrust_core::{Error, Result};

const CHUNK_BYTES: u64 = 32 << 20;
const UPDATE_BYTES: usize = 65536;

#[derive(Clone, Copy)]
pub(crate) struct StreamSlice {
    chunk: usize,
    offset: u64,
    size: u64,
}

struct Chunk {
    slice: Slice,
    memory_type_bits: u32,
    ranges: Ranges,
}

#[derive(Default)]
pub(crate) struct StreamPool {
    chunks: Vec<Option<Chunk>>,
    retired: Vec<(ImageId, u32)>,
    vacant: Vec<ImageId>,
    limit: usize,
}

impl StreamPool {
    pub fn take(
        &mut self,
        context: &Context,
        memory: &mut Memory,
        needs: vk::MemoryRequirements,
    ) -> Result<Option<(StreamSlice, Slice)>> {
        for index in 0..self.limit {
            if self.chunks[index].is_none() {
                let whole = vk::MemoryRequirements {
                    size: CHUNK_BYTES,
                    ..needs
                };
                let flags = vk::MemoryPropertyFlags::DEVICE_LOCAL;
                self.chunks[index] = Some(Chunk {
                    slice: memory.allocate(context, whole, flags, false, true)?,
                    memory_type_bits: needs.memory_type_bits,
                    ranges: Ranges::new(CHUNK_BYTES),
                });
            }
            if let Some(chunk) = &mut self.chunks[index]
                && chunk.memory_type_bits == needs.memory_type_bits
                && let Some(offset) = chunk.ranges.take(needs.size, needs.alignment)
            {
                let streamed = StreamSlice {
                    chunk: index,
                    offset,
                    size: needs.size,
                };
                return Ok(Some((
                    streamed,
                    Slice {
                        offset,
                        ..chunk.slice
                    },
                )));
            }
        }
        Ok(None)
    }

    pub fn free_slot(&mut self, id: ImageId) {
        self.vacant.push(id);
    }

    pub fn vacant_slot(&mut self) -> Option<ImageId> {
        self.vacant.pop()
    }

    fn give(&mut self, context: &Context, memory: &mut Memory, slice: StreamSlice) {
        let Some(chunk) = &mut self.chunks[slice.chunk] else {
            return;
        };
        chunk.ranges.give(slice.offset, slice.size);
        if chunk.ranges.is_empty() {
            memory.release_dedicated(context, chunk.slice);
            self.chunks[slice.chunk] = None;
        }
    }
}

impl Gpu {
    pub fn set_stream_budget(&mut self, bytes: u64) {
        self.stream.limit = (bytes / CHUNK_BYTES).max(1) as usize;
        if self.stream.chunks.len() < self.stream.limit {
            self.stream.chunks.resize_with(self.stream.limit, || None);
        }
    }

    pub fn create_streamed_image(&mut self, desc: ImageDesc) -> Result<Option<ImageId>> {
        let Some(image) = Image::streamed(&self.context, &mut self.memory, &mut self.stream, desc)? else {
            return Ok(None);
        };
        let slot = self.stream.vacant.pop();
        self.add_image(image, slot).map(Some)
    }

    pub fn retire_image(&mut self, id: ImageId) {
        self.stream.retired.push((id, FRAMES as u32));
    }

    pub(crate) fn release_retired(&mut self) {
        let mut index = 0;
        while index < self.stream.retired.len() {
            let (id, frames) = self.stream.retired[index];
            if frames > 0 {
                self.stream.retired[index].1 -= 1;
                index += 1;
                continue;
            }
            self.stream.retired.swap_remove(index);
            let vacant = Image::vacant(self.images[id.0 as usize].desc);
            let image = std::mem::replace(&mut self.images[id.0 as usize], vacant);
            image.destroy(&self.context);
            if let Some(slice) = image.streamed {
                self.stream.give(&self.context, &mut self.memory, slice);
            }
            if let Some(slice) = image.dedicated {
                self.memory.release_dedicated(&self.context, slice);
            }
            self.stream.vacant.push(id);
        }
    }

    pub fn mapped(&self, id: BufferId, bytes: usize) -> Result<&[u8]> {
        let buffer = self.buffer(id)?;
        if buffer.slice.mapped.is_null() || bytes as u64 > buffer.size {
            return Err(Error::new(
                "gpu.read",
                "buffer is not readable or the range is out of bounds",
            ));
        }
        Ok(unsafe { std::slice::from_raw_parts(buffer.slice.mapped, bytes) })
    }
}

impl Commands<'_> {
    pub fn upload_images(&mut self, source: BufferId, uploads: &[ImageUpload]) -> Result<()> {
        if uploads.is_empty() {
            return Ok(());
        }
        let source = self.gpu.buffer(source)?.raw;
        let raw = self.raw;
        self.timed("stream", |device, _| {
            for upload in uploads {
                let image = &self.gpu.images[upload.image.0 as usize];
                prepare_images(device, raw, image);
                copy_regions(device, raw, image, source, upload.offset);
            }
        });
        self.full_barrier();
        Ok(())
    }

    pub fn update_buffer(&mut self, target: BufferId, bytes: &[u8]) -> Result<()> {
        self.write_buffer(target, bytes)?;
        self.full_barrier();
        Ok(())
    }

    pub fn write_buffer(&mut self, target: BufferId, bytes: &[u8]) -> Result<()> {
        self.write_buffer_at(target, 0, bytes)
    }

    pub fn settle(&mut self) {
        self.full_barrier();
    }

    pub fn write_buffer_at(&mut self, target: BufferId, start: u64, bytes: &[u8]) -> Result<()> {
        let buffer = self.gpu.buffer(target)?;
        if !start.is_multiple_of(4)
            || start + bytes.len() as u64 > buffer.size
            || !bytes.len().is_multiple_of(4)
        {
            return Err(Error::new("gpu.update", "range is out of bounds or not aligned"));
        }
        for (index, part) in bytes.chunks(UPDATE_BYTES).enumerate() {
            let offset = start + (index * UPDATE_BYTES) as u64;
            unsafe {
                self.gpu
                    .context
                    .device
                    .cmd_update_buffer(self.raw, buffer.raw, offset, part);
            }
        }
        Ok(())
    }

    pub fn clear_buffer(&mut self, target: BufferId, [offset, bytes]: [u64; 2]) -> Result<()> {
        let buffer = self.gpu.buffer(target)?;
        if offset + bytes > buffer.size || !(offset | bytes).is_multiple_of(4) || bytes == 0 {
            return Err(Error::new("gpu.clear", "range is out of bounds or not aligned"));
        }
        unsafe {
            self.gpu
                .context
                .device
                .cmd_fill_buffer(self.raw, buffer.raw, offset, bytes, 0);
        }
        Ok(())
    }

    pub fn move_words(&mut self, source: BufferId, target: BufferId, refill: u32) -> Result<()> {
        let (from, to) = (self.gpu.buffer(source)?, self.gpu.buffer(target)?);
        let copy = [vk::BufferCopy::default().size(from.size.min(to.size))];
        let (from, to) = (from.raw, to.raw);
        self.full_barrier();
        unsafe {
            let device = &self.gpu.context.device;
            device.cmd_copy_buffer(self.raw, from, to, &copy);
        }
        self.full_barrier();
        let host = [vk::MemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
            .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
            .dst_stage_mask(vk::PipelineStageFlags2::HOST)
            .dst_access_mask(vk::AccessFlags2::HOST_READ)];
        unsafe {
            let device = &self.gpu.context.device;
            device.cmd_fill_buffer(self.raw, from, 0, vk::WHOLE_SIZE, refill);
            device.cmd_pipeline_barrier2(self.raw, &vk::DependencyInfo::default().memory_barriers(&host));
        }
        self.full_barrier();
        Ok(())
    }
}
