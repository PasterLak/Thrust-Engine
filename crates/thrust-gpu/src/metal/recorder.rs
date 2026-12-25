use crate::metal::residency::Residency;
use crate::metal::timing::RawSamples;
use crate::metal::{RawCommands, missing};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{
    MTLAccelerationStructureCommandEncoder, MTLBarrierScope, MTLBlitCommandEncoder, MTLBuffer,
    MTLCommandBuffer, MTLCommandEncoder, MTLComputeCommandEncoder, MTLDispatchType, MTLFence,
};
use std::rc::Rc;
use thrust_core::Result;

pub(crate) type RawFence = Retained<ProtocolObject<dyn MTLFence>>;
type Compute = Retained<ProtocolObject<dyn MTLComputeCommandEncoder>>;
type Blit = Retained<ProtocolObject<dyn MTLBlitCommandEncoder>>;
type Build = Retained<ProtocolObject<dyn MTLAccelerationStructureCommandEncoder>>;

pub(crate) const TABLE_SLOT: usize = 0;
const MARKS_SLOT: usize = 2;

enum Encoder {
    None,
    Compute(Compute),
    Blit(Blit),
    Build(Build),
}

pub(crate) struct Recorder {
    pub commands: RawCommands,
    pub fence: RawFence,
    residency: Rc<Residency>,
    encoder: Encoder,
}

impl Recorder {
    pub fn new(commands: RawCommands, fence: RawFence, residency: Rc<Residency>) -> Self {
        Self {
            commands,
            fence,
            residency,
            encoder: Encoder::None,
        }
    }

    pub fn compute(&mut self, table: &ProtocolObject<dyn MTLBuffer>) -> Result<Compute> {
        if let Encoder::Compute(encoder) = &self.encoder {
            return Ok(encoder.clone());
        }
        self.end();
        let encoder = self
            .commands
            .computeCommandEncoderWithDispatchType(MTLDispatchType::Concurrent)
            .ok_or_else(missing("a compute encoder"))?;
        encoder.waitForFence(&self.fence);
        self.residency.use_in_compute(&encoder);
        unsafe {
            encoder.setBuffer_offset_atIndex(Some(table), 0, TABLE_SLOT);
            encoder.setBuffer_offset_atIndex(Some(table), 0, MARKS_SLOT);
        }
        self.encoder = Encoder::Compute(encoder.clone());
        Ok(encoder)
    }

    pub fn blit(&mut self) -> Result<Blit> {
        if let Encoder::Blit(encoder) = &self.encoder {
            return Ok(encoder.clone());
        }
        self.end();
        let encoder = self
            .commands
            .blitCommandEncoder()
            .ok_or_else(missing("a blit encoder"))?;
        encoder.waitForFence(&self.fence);
        self.encoder = Encoder::Blit(encoder.clone());
        Ok(encoder)
    }

    pub fn build(&mut self) -> Result<Build> {
        if let Encoder::Build(encoder) = &self.encoder {
            return Ok(encoder.clone());
        }
        self.end();
        let encoder = self
            .commands
            .accelerationStructureCommandEncoder()
            .ok_or_else(missing("a build encoder"))?;
        encoder.waitForFence(&self.fence);
        self.residency.use_in_build(&encoder);
        self.encoder = Encoder::Build(encoder.clone());
        Ok(encoder)
    }

    pub fn label(&self, name: &str) {
        let name = NSString::from_str(name);
        match &self.encoder {
            Encoder::None => {}
            Encoder::Compute(encoder) => encoder.setLabel(Some(&name)),
            Encoder::Blit(encoder) => encoder.setLabel(Some(&name)),
            Encoder::Build(encoder) => encoder.setLabel(Some(&name)),
        }
    }

    pub fn sample(&self, samples: &RawSamples, index: usize) {
        unsafe {
            match &self.encoder {
                Encoder::None => {}
                Encoder::Compute(encoder) => {
                    encoder.sampleCountersInBuffer_atSampleIndex_withBarrier(samples, index, false);
                }
                Encoder::Blit(encoder) => {
                    encoder.sampleCountersInBuffer_atSampleIndex_withBarrier(samples, index, false);
                }
                Encoder::Build(encoder) => {
                    encoder.sampleCountersInBuffer_atSampleIndex_withBarrier(samples, index, false);
                }
            }
        }
    }

    pub fn barrier(&mut self) {
        match &self.encoder {
            Encoder::Compute(encoder) => {
                encoder.memoryBarrierWithScope(MTLBarrierScope::Buffers | MTLBarrierScope::Textures);
            }
            _ => self.end(),
        }
    }

    pub fn end(&mut self) {
        match std::mem::replace(&mut self.encoder, Encoder::None) {
            Encoder::None => {}
            Encoder::Compute(encoder) => {
                encoder.updateFence(&self.fence);
                encoder.endEncoding();
            }
            Encoder::Blit(encoder) => {
                encoder.updateFence(&self.fence);
                encoder.endEncoding();
            }
            Encoder::Build(encoder) => {
                encoder.updateFence(&self.fence);
                encoder.endEncoding();
            }
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.end();
    }
}
