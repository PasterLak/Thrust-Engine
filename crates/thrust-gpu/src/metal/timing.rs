use crate::metal::RawDevice;
use crate::types::{MAX_PASSES, PassTiming};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSRange;
use objc2_metal::{
    MTLCommonCounterSetTimestamp, MTLCounterSampleBuffer, MTLCounterSampleBufferDescriptor,
    MTLCounterSamplingPoint, MTLCounterSet, MTLDevice, MTLStorageMode,
};

pub(crate) type RawSamples = Retained<ProtocolObject<dyn MTLCounterSampleBuffer>>;

const TICKS_PER_MILLISECOND: f64 = 1e6;
const SAMPLES: usize = MAX_PASSES as usize * 2;

pub(crate) struct Timer {
    pub samples: Option<RawSamples>,
    pub names: Vec<&'static str>,
}

fn create(device: &RawDevice) -> Option<RawSamples> {
    let points = [
        MTLCounterSamplingPoint::AtDispatchBoundary,
        MTLCounterSamplingPoint::AtBlitBoundary,
        MTLCounterSamplingPoint::AtDrawBoundary,
    ];
    if !points
        .into_iter()
        .all(|point| device.supportsCounterSampling(point))
    {
        return None;
    }
    let sets = device.counterSets()?;
    let set = sets
        .iter()
        .find(|set| &*set.name() == unsafe { MTLCommonCounterSetTimestamp })?;
    let info = MTLCounterSampleBufferDescriptor::new();
    info.setCounterSet(Some(&set));
    info.setStorageMode(MTLStorageMode::Shared);
    unsafe { info.setSampleCount(SAMPLES) };
    device.newCounterSampleBufferWithDescriptor_error(&info).ok()
}

impl Timer {
    pub fn new(device: &RawDevice) -> Self {
        Self {
            samples: create(device),
            names: Vec::with_capacity(MAX_PASSES as usize),
        }
    }

    pub fn open(&mut self, name: &'static str) -> Option<usize> {
        if self.samples.is_none() || self.names.len() * 2 >= SAMPLES {
            return None;
        }
        self.names.push(name);
        Some(self.names.len() * 2 - 2)
    }

    pub fn read(&mut self, whole: f64, timings: &mut Vec<PassTiming>) {
        let range = NSRange::new(0, self.names.len() * 2);
        let data = self
            .samples
            .as_ref()
            .filter(|_| range.length > 0)
            .and_then(|samples| unsafe { samples.resolveCounterRange(range) });
        let Some(data) = data else {
            self.names.clear();
            timings.push(PassTiming {
                name: "frame",
                milliseconds: (whole * 1000.0) as f32,
            });
            return;
        };
        let bytes = unsafe { data.as_bytes_unchecked() };
        let ticks = bytes
            .as_chunks::<8>()
            .0
            .iter()
            .map(|word| u64::from_ne_bytes(*word));
        let ends = ticks.clone().skip(1).step_by(2);
        for ((name, start), end) in self.names.drain(..).zip(ticks.step_by(2)).zip(ends) {
            timings.push(PassTiming {
                name,
                milliseconds: (end.saturating_sub(start) as f64 / TICKS_PER_MILLISECOND) as f32,
            });
        }
    }
}
