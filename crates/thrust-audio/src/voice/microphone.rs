use super::{Gate, Talker, TalkerDesc, VoicePacket};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use thrust_core::{Error, Result};

const BLOCK: usize = 256;
const BLOCKS: usize = 64;
const PACKETS: usize = 32;

struct Heard {
    samples: [f32; BLOCK],
    count: usize,
}

#[derive(Default)]
struct Shared {
    gate: AtomicU8,
    talking: AtomicBool,
}

pub struct Microphone {
    _stream: Stream,
    packets: Receiver<VoicePacket>,
    shared: Arc<Shared>,
}

fn failed(error: impl std::fmt::Display) -> Error {
    Error::new("audio.microphone", error.to_string())
}

fn name(device: &Device) -> Option<String> {
    Some(device.description().ok()?.name().to_owned())
}

fn number(gate: Gate) -> u8 {
    match gate {
        Gate::Voice => 0,
        Gate::Open => 1,
        Gate::Closed => 2,
    }
}

impl Microphone {
    pub fn names() -> Vec<String> {
        let devices = cpal::default_host().input_devices();
        devices.map_or_else(
            |_| Vec::new(),
            |devices| devices.filter_map(|device| name(&device)).collect(),
        )
    }

    pub fn start(wanted: Option<&str>, desc: TalkerDesc) -> Result<Self> {
        let host = cpal::default_host();
        let chosen = wanted.and_then(|wanted| {
            let mut devices = host.input_devices().ok()?;
            devices.find(|device| name(device).as_deref() == Some(wanted))
        });
        let device = chosen
            .or_else(|| host.default_input_device())
            .ok_or_else(|| failed("no microphone"))?;
        let supported = device.default_input_config().map_err(failed)?;
        let config = supported.config();
        let rate = config.sample_rate as f32;
        let (to, heard) = sync_channel(BLOCKS);
        let stream = match supported.sample_format() {
            SampleFormat::F32 => open::<f32>(&device, config, to),
            SampleFormat::I16 => open::<i16>(&device, config, to),
            SampleFormat::I32 => open::<i32>(&device, config, to),
            other => Err(failed(format!("unsupported sample format {other}"))),
        }?;
        let mut talker = Talker::new(desc)?;
        let shared = Arc::new(Shared::default());
        shared.gate.store(number(desc.gate), Ordering::Relaxed);
        let (out, packets) = sync_channel(PACKETS);
        let own = shared.clone();
        std::thread::Builder::new()
            .name("voice".into())
            .spawn(move || listen(&heard, &mut talker, rate, &own, &out))
            .map_err(failed)?;
        stream.play().map_err(failed)?;
        Ok(Self {
            _stream: stream,
            packets,
            shared,
        })
    }

    pub fn next_packet(&mut self) -> Option<VoicePacket> {
        self.packets.try_recv().ok()
    }

    pub fn set_gate(&self, gate: Gate) {
        self.shared.gate.store(number(gate), Ordering::Relaxed);
    }

    pub fn is_talking(&self) -> bool {
        self.shared.talking.load(Ordering::Relaxed)
    }
}

fn listen(
    heard: &Receiver<Heard>,
    talker: &mut Talker,
    rate: f32,
    shared: &Shared,
    out: &SyncSender<VoicePacket>,
) {
    while let Ok(block) = heard.recv() {
        talker.set_gate(match shared.gate.load(Ordering::Relaxed) {
            0 => Gate::Voice,
            1 => Gate::Open,
            _ => Gate::Closed,
        });
        let send = |packet| {
            let _ = out.try_send(packet);
        };
        if talker.hear(&block.samples[..block.count], rate, send).is_err() {
            break;
        }
        shared.talking.store(talker.is_talking(), Ordering::Relaxed);
    }
}

fn open<T: SizedSample>(device: &Device, config: StreamConfig, to: SyncSender<Heard>) -> Result<Stream>
where
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels).max(1);
    let read = move |data: &[T], _: &cpal::InputCallbackInfo| {
        for part in data.chunks(BLOCK * channels) {
            let mut heard = Heard {
                samples: [0.0; BLOCK],
                count: part.len() / channels,
            };
            for (sample, frame) in heard.samples.iter_mut().zip(part.chunks_exact(channels)) {
                let sum: f32 = frame.iter().map(|value| f32::from_sample(*value)).sum();
                *sample = sum / channels as f32;
            }
            let _ = to.try_send(heard);
        }
    };
    device
        .build_input_stream(config, read, |error| eprintln!("[microphone] {error}"), None)
        .map_err(failed)
}
