use crate::{Frame, Source};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, Stream, StreamConfig};
use thrust_core::{Error, Result};

const BLOCK: usize = 256;

pub struct Output {
    stream: Stream,
}

impl Output {
    pub fn start(source: impl Source) -> Result<Self> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or_else(|| Error::new("audio.device", "no output device"))?;
        let supported = device
            .default_output_config()
            .map_err(|error| Error::new("audio.format", error.to_string()))?;
        let format = supported.sample_format();
        let config = supported.config();
        let stream = match format {
            SampleFormat::F32 => open::<f32>(&device, config, source),
            SampleFormat::I16 => open::<i16>(&device, config, source),
            SampleFormat::I32 => open::<i32>(&device, config, source),
            other => Err(Error::new(
                "audio.format",
                format!("unsupported sample format {other}"),
            )),
        }?;
        let output = Self { stream };
        output.set_playing(true)?;
        Ok(output)
    }

    pub fn set_playing(&self, playing: bool) -> Result<()> {
        let outcome = if playing {
            self.stream.play()
        } else {
            self.stream.pause()
        };
        outcome.map_err(|error| Error::new("audio.stream", error.to_string()))
    }
}

fn open<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: StreamConfig,
    mut source: impl Source,
) -> Result<Stream> {
    let channels = usize::from(config.channels).max(1);
    let rate = config.sample_rate as f32;
    let mut block = [Frame::default(); BLOCK];
    let write = move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
        for part in data.chunks_mut(BLOCK * channels) {
            let frames = &mut block[..part.len().div_ceil(channels)];
            source.fill(frames, rate);
            for (samples, frame) in part.chunks_mut(channels).zip(frames.iter()) {
                spread(samples, *frame);
            }
        }
    };
    device
        .build_output_stream(config, write, |error| eprintln!("[audio] {error}"), None)
        .map_err(|error| Error::new("audio.stream", error.to_string()))
}

fn spread<T: SizedSample + FromSample<f32>>(samples: &mut [T], [left, right]: Frame) {
    if let [only] = samples {
        *only = T::from_sample((left + right) * 0.5);
        return;
    }
    for (channel, sample) in samples.iter_mut().enumerate() {
        *sample = match channel {
            0 => T::from_sample(left),
            1 => T::from_sample(right),
            _ => T::from_sample(0.0),
        };
    }
}
