mod clip;
mod output;
mod synth;
mod wave;

pub use clip::{Clip, Playhead};
pub use output::Output;
pub use synth::{Decay, Echo, Filter, Glide, Noise, Sine};
pub use wave::save_wav;

pub type Frame = [f32; 2];

pub trait Source: Send + 'static {
    fn fill(&mut self, frames: &mut [Frame], rate: f32);
}
