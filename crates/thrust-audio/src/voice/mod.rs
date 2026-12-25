#[cfg_attr(target_family = "wasm", path = "microphone_web.rs")]
mod microphone;
mod pace;
mod speech;
mod talker;

pub use microphone::Microphone;
pub use speech::{Mouth, Speech, speech};
pub use talker::{Gate, Talker, TalkerDesc};

pub(crate) const RATE: f32 = 48_000.0;
pub(crate) const FRAME: usize = 960;
pub(crate) const HEAD: usize = 3;
pub const MOST_VOICE_BYTES: usize = 320;

#[derive(Clone, Copy)]
pub struct VoicePacket {
    bytes: [u8; MOST_VOICE_BYTES],
    length: u16,
}

impl VoicePacket {
    pub(crate) fn new(bytes: &[u8]) -> Option<Self> {
        let mut packet = Self {
            bytes: [0; MOST_VOICE_BYTES],
            length: bytes.len() as u16,
        };
        packet.bytes.get_mut(..bytes.len())?.copy_from_slice(bytes);
        Some(packet)
    }
}

impl std::ops::Deref for VoicePacket {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.bytes[..usize::from(self.length)]
    }
}

pub(crate) fn loudness(samples: &[f32]) -> f32 {
    let sum: f32 = samples.iter().map(|sample| sample * sample).sum();
    (sum / samples.len().max(1) as f32).sqrt()
}
