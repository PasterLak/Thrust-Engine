use crate::keeper::{Alarm, Keeper, Line, Loan};
use crate::{Frame, Source};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, SampleFormat, SizedSample, Stream, StreamConfig};
use thrust_core::{Error, Result};

const BLOCK: usize = 256;

pub struct Output {
    keeper: Keeper,
}

impl Output {
    pub fn start(source: impl Source) -> Result<Self> {
        let keeper = Keeper::start::<Stream>(source)?;
        Ok(Self { keeper })
    }

    pub fn is_lost(&self) -> bool {
        self.keeper.is_lost()
    }

    pub fn set_playing(&self, playing: bool) -> Result<()> {
        self.keeper.set_playing(playing)
    }
}

impl Line for Stream {
    fn open(loan: Loan, alarm: Alarm) -> Result<Self> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or_else(|| Error::new("audio.device", "no output device"))?;
        let supported = device
            .default_output_config()
            .map_err(|error| Error::new("audio.format", error.to_string()))?;
        let format = supported.sample_format();
        let config = supported.config();
        match format {
            SampleFormat::F32 => open::<f32>(&device, config, loan, alarm),
            SampleFormat::I16 => open::<i16>(&device, config, loan, alarm),
            SampleFormat::I32 => open::<i32>(&device, config, loan, alarm),
            other => Err(Error::new(
                "audio.format",
                format!("unsupported sample format {other}"),
            )),
        }
    }

    fn play(&self, playing: bool) -> Result<()> {
        let outcome = if playing {
            StreamTrait::play(self)
        } else {
            self.pause()
        };
        outcome.map_err(|error| Error::new("audio.stream", error.to_string()))
    }
}

fn open<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: StreamConfig,
    mut loan: Loan,
    alarm: Alarm,
) -> Result<Stream> {
    let channels = usize::from(config.channels).max(1);
    let rate = config.sample_rate as f32;
    let mut block = [Frame::default(); BLOCK];
    let write = move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
        for part in data.chunks_mut(BLOCK * channels) {
            let frames = &mut block[..part.len().div_ceil(channels)];
            loan.fill(frames, rate);
            for (samples, frame) in part.chunks_mut(channels).zip(frames.iter()) {
                spread(samples, *frame);
            }
        }
    };
    let trouble = move |error: cpal::Error| {
        eprintln!("[audio] {error}");
        if !is_passing(error.kind()) {
            alarm.ring();
        }
    };
    device
        .build_output_stream(config, write, trouble, None)
        .map_err(|error| Error::new("audio.stream", error.to_string()))
}

fn is_passing(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged
    )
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
