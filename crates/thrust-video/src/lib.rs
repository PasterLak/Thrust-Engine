mod colors;
#[allow(unsafe_code)]
mod decoder;
mod movie;
mod reel;

pub use movie::{Movie, MovieDesc};
pub use reel::Reel;
