mod clip;
#[cfg_attr(target_family = "wasm", path = "output_web.rs")]
mod output;
mod space;
mod synth;
mod wave;

pub use clip::{Clip, Playhead};
pub use output::Output;
pub use space::{
    Boxes, Hit, Limits, Listener, MOST_OPENINGS, Material, Mixer, Opening, Room, Sound, SoundId, Space,
    Stream, Walls,
};
pub use synth::{Decay, Echo, Filter, Glide, Noise, Sine};
pub use wave::save_wav;

pub type Frame = [f32; 2];

pub trait Source: Send + 'static {
    fn fill(&mut self, frames: &mut [Frame], rate: f32);
}
