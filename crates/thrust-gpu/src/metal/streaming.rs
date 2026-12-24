use crate::metal::commands::Commands;
use crate::metal::device::Gpu;
use crate::metal::images::{Image, copy_mips};
use crate::types::{BufferId, FRAMES, ImageDesc, ImageId, ImageUpload};
use objc2_foundation::NSRange;
use objc2_metal::MTLBlitCommandEncoder;
use thrust_core::{Error, Result};

#[derive(Default)]
pub(crate) struct Stream {
    pub vacant: Vec<ImageId>,
    retired: Vec<(ImageId, u32)>,
    limit: u64,
    used: u64,
}

impl Gpu {
    pub fn set_stream_budget(&mut self, bytes: u64) {
        self.stream.limit = bytes;
    }

    pub fn create_streamed_image(&mut self, desc: ImageDesc) -> Result<Option<ImageId>> {
        let bytes = self.image_needs(desc)?.bytes;
        if self.stream.used + bytes > self.stream.limit {
            return Ok(None);
        }
        let mut image = Image::new(&self.device, desc)?;
        image.streamed = bytes;
        self.stream.used += bytes;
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
            self.drop_image(id);
        }
    }

    pub(crate) fn drop_image(&mut self, id: ImageId) {
        let old = self.vacate(id, self.images[id.0 as usize].desc);
        self.stream.used -= old.streamed;
        self.stream.vacant.push(id);
    }
}

impl Commands<'_> {
    pub fn upload_images(&mut self, source: BufferId, uploads: &[ImageUpload]) -> Result<()> {
        if uploads.is_empty() {
            return Ok(());
        }
        let encoder = self.record.blit()?;
        self.start("stream");
        let source = &self.gpu.buffer(source)?.raw;
        for upload in uploads {
            let image = &self.gpu.images[upload.image.0 as usize];
            copy_mips(&encoder, image, source, upload.offset)?;
        }
        self.stop();
        self.record.barrier();
        Ok(())
    }

    pub fn update_buffer(&mut self, target: BufferId, bytes: &[u8]) -> Result<()> {
        self.write_buffer(target, bytes)?;
        self.record.barrier();
        Ok(())
    }

    pub fn write_buffer(&mut self, target: BufferId, bytes: &[u8]) -> Result<()> {
        self.write_buffer_at(target, 0, bytes)
    }

    pub fn write_buffer_at(&mut self, target: BufferId, start: u64, bytes: &[u8]) -> Result<()> {
        let size = self.gpu.buffer(target)?.size;
        if !start.is_multiple_of(4) || start + bytes.len() as u64 > size || !bytes.len().is_multiple_of(4) {
            return Err(Error::new("gpu.update", "range is out of bounds or not aligned"));
        }
        if bytes.is_empty() {
            return Ok(());
        }
        let slot = self.gpu.frame;
        let device = &self.gpu.device;
        let (source, offset) = self.gpu.frames[slot].ring.put(device, bytes)?;
        let encoder = self.record.blit()?;
        let target = &self.gpu.buffer(target)?.raw;
        unsafe {
            encoder.copyFromBuffer_sourceOffset_toBuffer_destinationOffset_size(
                &source,
                offset,
                target,
                start as usize,
                bytes.len(),
            );
        }
        Ok(())
    }

    pub fn clear_buffer(&mut self, target: BufferId, [offset, bytes]: [u64; 2]) -> Result<()> {
        let buffer = self.gpu.buffer(target)?;
        if offset + bytes > buffer.size || !(offset | bytes).is_multiple_of(4) || bytes == 0 {
            return Err(Error::new("gpu.clear", "range is out of bounds or not aligned"));
        }
        let range = NSRange::new(offset as usize, bytes as usize);
        self.record.blit()?.fillBuffer_range_value(&buffer.raw, range, 0);
        Ok(())
    }

    pub fn move_words(&mut self, source: BufferId, target: BufferId, refill: u32) -> Result<()> {
        let bytes = refill.to_ne_bytes();
        if bytes.iter().any(|byte| *byte != bytes[0]) {
            return Err(Error::new(
                "gpu.refill",
                "the four bytes of a refill must be equal",
            ));
        }
        let (from, to) = (self.gpu.buffer(source)?, self.gpu.buffer(target)?);
        self.record.barrier();
        unsafe {
            self.record
                .blit()?
                .copyFromBuffer_sourceOffset_toBuffer_destinationOffset_size(
                    &from.raw,
                    0,
                    &to.raw,
                    0,
                    from.size.min(to.size) as usize,
                );
        }
        self.record.barrier();
        let range = NSRange::new(0, from.size as usize);
        self.record
            .blit()?
            .fillBuffer_range_value(&from.raw, range, bytes[0]);
        self.record.barrier();
        Ok(())
    }
}
