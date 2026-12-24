use crate::metal::device::Gpu;
use crate::metal::images::{Buffer, Image, copy_mips};
use crate::metal::recorder::Recorder;
use crate::metal::{RawBuffer, RawCommands, RawDevice, SHARED, missing};
use crate::types::{BufferId, BufferKind, ImageDesc, ImageId};
use objc2::runtime::ProtocolObject;
use objc2_metal::{MTLBlitCommandEncoder, MTLBuffer, MTLDevice};
use thrust_core::{Error, Result};

const RING_BYTES: usize = 1 << 20;
const STAGE_BYTES: usize = 32 << 20;
const STAGE_ALIGNMENT: usize = 16;

#[derive(Default)]
pub(crate) struct Ring {
    buffer: Option<RawBuffer>,
    used: usize,
}

impl Ring {
    pub fn rewind(&mut self) {
        self.used = 0;
    }

    pub fn put(&mut self, device: &RawDevice, bytes: &[u8]) -> Result<(RawBuffer, usize)> {
        let length = self.buffer.as_ref().map_or(0, |buffer| buffer.length());
        let buffer = match &self.buffer {
            Some(buffer) if self.used + bytes.len() <= length => buffer.clone(),
            _ => {
                let size = (length * 2).max(RING_BYTES).max(bytes.len());
                self.used = 0;
                let buffer = device
                    .newBufferWithLength_options(size, SHARED)
                    .ok_or_else(missing("an update buffer"))?;
                self.buffer.insert(buffer).clone()
            }
        };
        let offset = self.used;
        unsafe {
            let target = buffer.contents().as_ptr().cast::<u8>().add(offset);
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
        }
        self.used = (offset + bytes.len()).next_multiple_of(STAGE_ALIGNMENT);
        Ok((buffer, offset))
    }
}

fn check(desc: ImageDesc, data: &[u8]) -> Result<()> {
    if data.len() == desc.bytes() {
        return Ok(());
    }
    let text = format!("{} bytes, expected {}", data.len(), desc.bytes());
    Err(Error::new("gpu.image_data", text))
}

impl Gpu {
    fn staging(&self, bytes: &[u8]) -> Result<Buffer> {
        let staging = self.allocate(bytes.len() as u64, BufferKind::Upload)?;
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), staging.mapped, bytes.len()) };
        Ok(staging)
    }

    pub(crate) fn device_buffer(&self, bytes: &[u8]) -> Result<Buffer> {
        let target = self.allocate(bytes.len() as u64, BufferKind::Device)?;
        if bytes.is_empty() {
            return Ok(target);
        }
        let staging = self.staging(bytes)?;
        self.submit_once(|record| {
            unsafe {
                record
                    .blit()?
                    .copyFromBuffer_sourceOffset_toBuffer_destinationOffset_size(
                        &staging.raw,
                        0,
                        &target.raw,
                        0,
                        bytes.len(),
                    );
            }
            Ok(())
        })?;
        self.discard(staging);
        Ok(target)
    }

    pub fn create_buffer_with(&mut self, bytes: &[u8]) -> Result<BufferId> {
        let buffer = self.device_buffer(bytes)?;
        self.buffers.push(Some(buffer));
        let id = BufferId(self.buffers.len() as u32 - 1);
        self.scopes.note_buffer(id);
        Ok(id)
    }

    pub fn create_picture(&mut self, desc: ImageDesc, data: &[u8]) -> Result<ImageId> {
        check(desc, data)?;
        let staging = self.staging(data)?;
        let image = Image::new(&self.device, desc)?;
        self.submit_once(|record| copy_mips(&*record.blit()?, &image, &staging.raw, 0))?;
        self.discard(staging);
        let slot = self.stream.vacant.pop();
        self.add_image(image, slot)
    }

    pub fn uploader(&mut self) -> Result<Uploader> {
        let size = STAGE_BYTES as u64;
        Ok(Uploader {
            stages: [
                self.allocate(size, BufferKind::Upload)?,
                self.allocate(size, BufferKind::Upload)?,
            ],
            submitted: [None, None],
            record: self.recorder()?,
            current: 0,
            used: 0,
        })
    }
}

pub struct Uploader {
    stages: [Buffer; 2],
    submitted: [Option<RawCommands>; 2],
    record: Recorder,
    current: usize,
    used: usize,
}

impl Uploader {
    pub fn buffer(&mut self, gpu: &mut Gpu, parts: &[&[u8]]) -> Result<BufferId> {
        let size: usize = parts.iter().map(|part| part.len()).sum();
        let id = gpu.create_buffer(size as u64, BufferKind::Device)?;
        let mut target = 0;
        for part in parts {
            let mut rest = *part;
            while !rest.is_empty() {
                if self.used + STAGE_ALIGNMENT > STAGE_BYTES {
                    self.flip(gpu)?;
                }
                let (now, later) = rest.split_at(rest.len().min(STAGE_BYTES - self.used));
                let source = self.write(now);
                let stage = &self.stages[self.current];
                unsafe {
                    self.record
                        .blit()?
                        .copyFromBuffer_sourceOffset_toBuffer_destinationOffset_size(
                            &stage.raw,
                            source,
                            &gpu.buffer(id)?.raw,
                            target,
                            now.len(),
                        );
                }
                target += now.len();
                rest = later;
            }
        }
        Ok(id)
    }

    pub fn image(&mut self, gpu: &mut Gpu, desc: ImageDesc, data: &[u8]) -> Result<ImageId> {
        check(desc, data)?;
        if data.len() > STAGE_BYTES {
            return Err(Error::new("gpu.image_data", "the image is larger than a stage"));
        }
        let id = gpu.create_image(desc)?;
        if self.used + data.len() > STAGE_BYTES {
            self.flip(gpu)?;
        }
        let source = self.write(data);
        let stage = &self.stages[self.current];
        let encoder = self.record.blit()?;
        copy_mips(&encoder, &gpu.images[id.0 as usize], &stage.raw, source as u64)?;
        Ok(id)
    }

    pub fn finish(mut self, gpu: &mut Gpu) -> Result<()> {
        gpu.commit(&mut self.record);
        gpu.wait_idle()?;
        for stage in &self.stages {
            gpu.residency.remove(ProtocolObject::from_ref(&*stage.raw));
        }
        Ok(())
    }

    fn write(&mut self, bytes: &[u8]) -> usize {
        let offset = self.used;
        unsafe {
            let target = self.stages[self.current].mapped.add(offset);
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
        }
        self.used = (offset + bytes.len()).next_multiple_of(STAGE_ALIGNMENT);
        offset
    }

    fn flip(&mut self, gpu: &Gpu) -> Result<()> {
        gpu.commit(&mut self.record);
        let next = gpu.recorder()?;
        self.submitted[self.current] = Some(std::mem::replace(&mut self.record, next).commands.clone());
        self.current ^= 1;
        self.used = 0;
        match self.submitted[self.current].take() {
            Some(commands) => gpu.finish(&commands),
            None => Ok(()),
        }
    }
}
