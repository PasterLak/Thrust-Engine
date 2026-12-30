use crate::{Clip, Frame};
use std::io::Cursor;
use std::sync::Arc;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as Trouble;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::{MetadataOptions, RawValue};
use symphonia::core::units::Timestamp;
use thrust_core::{Error, Result};

const RUN_UP: u64 = 16_384;

#[derive(Clone)]
pub struct Track {
    bytes: Arc<[u8]>,
    rate: u32,
    frames: Option<u64>,
    turn: Option<[u64; 2]>,
}

pub(crate) struct Reader {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track: u32,
    rate: u32,
    frames: Option<u64>,
    at: u64,
    wanted: u64,
    samples: Vec<f32>,
    channels: usize,
    used: usize,
}

fn broken(trouble: impl std::fmt::Display) -> Error {
    Error::new("audio.decode", trouble.to_string())
}

fn number(value: &RawValue) -> Option<u64> {
    match value {
        RawValue::String(text) => text.trim().parse().ok(),
        RawValue::UnsignedInt(number) => Some(*number),
        _ => None,
    }
}

impl Reader {
    pub fn open(bytes: Arc<[u8]>) -> Result<Self> {
        let stream =
            MediaSourceStream::new(Box::new(Cursor::new(bytes)), MediaSourceStreamOptions::default());
        let format = symphonia::default::get_probe()
            .probe(
                &Hint::new(),
                stream,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .map_err(broken)?;
        let track = format.default_track(TrackType::Audio);
        let track = track.ok_or_else(|| broken("no sound in the file"))?;
        let codec = track.codec_params.as_ref().and_then(|codec| codec.audio());
        let codec = codec.ok_or_else(|| broken("unknown kind of sound"))?;
        let rate = codec.sample_rate.filter(|rate| *rate > 0);
        let rate = rate.ok_or_else(|| broken("no sample rate"))?;
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(codec, &AudioDecoderOptions::default())
            .map_err(broken)?;
        Ok(Self {
            decoder,
            track: track.id,
            rate,
            frames: track.num_frames.filter(|frames| *frames > 0),
            format,
            at: 0,
            wanted: 0,
            samples: Vec::new(),
            channels: 1,
            used: 0,
        })
    }

    fn turn(&mut self) -> Option<[u64; 2]> {
        let mut marks = [None; 3];
        let metadata = self.format.metadata();
        for tag in metadata.current().iter().flat_map(|found| &found.media.tags) {
            for (mark, name) in marks.iter_mut().zip(["LOOPSTART", "LOOPLENGTH", "LOOPEND"]) {
                if tag.raw.key.eq_ignore_ascii_case(name) {
                    *mark = number(&tag.raw.value);
                }
            }
        }
        let [start, length, end] = marks;
        let start = start?;
        let end = end.or_else(|| start.checked_add(length?)).or(self.frames)?;
        Some([start, end])
    }

    pub fn seek(&mut self, frame: u64) -> Result<()> {
        let from = frame.saturating_sub(RUN_UP);
        let ts = Timestamp::new(from as i64);
        let place = SeekTo::Timestamp {
            ts,
            track_id: self.track,
        };
        self.format.seek(SeekMode::Accurate, place).map_err(broken)?;
        self.decoder.reset();
        self.samples.clear();
        self.used = 0;
        (self.wanted, self.at) = (frame, frame);
        Ok(())
    }

    fn refill(&mut self) -> Result<bool> {
        self.samples.clear();
        self.used = 0;
        let packet = match self.format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) | Err(Trouble::ResetRequired) => return Ok(false),
            Err(trouble) => return Err(broken(trouble)),
        };
        if packet.track_id != self.track {
            return Ok(true);
        }
        let start = packet.pts.get() + packet.trim_start.get() as i64;
        match self.decoder.decode(&packet) {
            Ok(sound) => {
                self.channels = sound.num_planes().max(1);
                sound.copy_to_vec_interleaved(&mut self.samples);
            }
            Err(Trouble::DecodeError(_)) => return Ok(true),
            Err(trouble) => return Err(broken(trouble)),
        }
        self.at = start.max(0) as u64;
        let early = self.wanted.saturating_sub(self.at) as usize;
        self.used = (early * self.channels).min(self.samples.len());
        self.at += (self.used / self.channels) as u64;
        Ok(true)
    }

    pub fn at(&self) -> u64 {
        self.at
    }

    pub fn read(&mut self, out: &mut [Frame]) -> Result<usize> {
        let mut done = 0;
        while done < out.len() {
            let left = &self.samples[self.used..];
            if left.len() < self.channels {
                if !self.refill()? {
                    break;
                }
                continue;
            }
            let count = (left.len() / self.channels).min(out.len() - done);
            for (frame, sound) in out[done..done + count]
                .iter_mut()
                .zip(left.chunks_exact(self.channels))
            {
                *frame = [sound[0], *sound.get(1).unwrap_or(&sound[0])];
            }
            self.used += count * self.channels;
            self.at += count as u64;
            self.wanted = self.at;
            done += count;
        }
        Ok(done)
    }
}

impl Track {
    pub fn open(bytes: impl Into<Arc<[u8]>>) -> Result<Self> {
        let bytes = bytes.into();
        let mut reader = Reader::open(bytes.clone())?;
        let track = Self {
            bytes,
            rate: reader.rate,
            frames: reader.frames,
            turn: None,
        };
        Ok(match reader.turn() {
            Some([start, end]) => track.with_loop(start, end),
            None => track,
        })
    }

    #[must_use]
    pub fn with_loop(self, start: u64, end: u64) -> Self {
        let end = self.frames.map_or(end, |frames| frames.min(end));
        Self {
            turn: (start < end).then_some([start, end]),
            ..self
        }
    }

    pub fn loop_points(&self) -> Option<[u64; 2]> {
        self.turn
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    pub fn frames(&self) -> Option<u64> {
        self.frames
    }

    pub fn bytes(&self) -> usize {
        self.bytes.len()
    }

    pub fn decode(&self) -> Result<Vec<Frame>> {
        let mut reader = self.reader()?;
        let mut block = [[0.0; 2]; 1024];
        let mut frames = Vec::with_capacity(self.frames.unwrap_or(0).min(1 << 25) as usize);
        loop {
            let count = reader.read(&mut block)?;
            frames.extend_from_slice(&block[..count]);
            if count < block.len() {
                return Ok(frames);
            }
        }
    }

    pub(crate) fn reader(&self) -> Result<Reader> {
        Reader::open(self.bytes.clone())
    }
}

impl Clip {
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut reader = Reader::open(bytes.into())?;
        let mut block = [[0.0; 2]; 1024];
        let mut samples = Vec::with_capacity(reader.frames.unwrap_or(0).min(1 << 26) as usize);
        loop {
            let count = reader.read(&mut block)?;
            samples.extend(block[..count].iter().map(|[left, right]| (left + right) * 0.5));
            if count < block.len() {
                samples.shrink_to_fit();
                return Ok(Self {
                    samples,
                    rate: reader.rate as f32,
                });
            }
        }
    }
}
