mod clip;
#[cfg(feature = "music")]
mod decode;
#[cfg(not(target_family = "wasm"))]
mod keeper;
#[cfg(feature = "music")]
mod music;
#[cfg_attr(target_family = "wasm", path = "output_web.rs")]
mod output;
mod space;
mod synth;
#[cfg(feature = "voice")]
mod voice;
mod wave;

pub use clip::{Clip, Playhead};
#[cfg(feature = "music")]
pub use decode::{Reader as TrackReader, Track};
#[cfg(feature = "music")]
pub use music::{Band, Change, MOST_LAYERS, Music, Song};
pub use output::Output;
pub use space::{
    Boxes, GROUPS, Hit, Limits, Listener, MOST_OPENINGS, Material, Mixer, Opening, Room, Sound, SoundId,
    Space, Stream, Walls,
};
pub use synth::{Decay, Echo, Filter, Glide, Noise, Sine};
#[cfg(feature = "voice")]
pub use voice::{Gate, MOST_VOICE_BYTES, Microphone, Mouth, Speech, Talker, TalkerDesc, VoicePacket, speech};
pub use wave::save_wav;

pub type Frame = [f32; 2];

pub trait Source: Send + 'static {
    fn fill(&mut self, frames: &mut [Frame], rate: f32);
}
