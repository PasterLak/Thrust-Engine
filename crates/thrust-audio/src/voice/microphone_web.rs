use super::{Gate, TalkerDesc, VoicePacket};
use thrust_core::{Error, Result};

pub struct Microphone(std::convert::Infallible);

impl Microphone {
    pub fn names() -> Vec<String> {
        Vec::new()
    }

    pub fn start(_name: Option<&str>, _desc: TalkerDesc) -> Result<Self> {
        Err(Error::new("audio.microphone", "browsers have no microphone yet"))
    }

    pub fn next_packet(&mut self) -> Option<VoicePacket> {
        match self.0 {}
    }

    pub fn set_gate(&self, _gate: Gate) {
        match self.0 {}
    }

    pub fn is_talking(&self) -> bool {
        match self.0 {}
    }
}
