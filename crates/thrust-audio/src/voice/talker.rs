use super::pace::Pace;
use super::{FRAME, HEAD, MOST_VOICE_BYTES, RATE, VoicePacket, loudness};
use opus_pure::{Application, Bandwidth, OpusEncoder, Signal};
use thrust_core::{Error, Result};

const BEFORE: usize = 2;
const HOLD: u32 = 20;
const OPENS: f32 = 3.0;
const QUIETEST: f32 = 0.004;
const WANTED: f32 = 0.1;
const GAINS: [f32; 2] = [0.3, 6.0];
const RUMBLE: f32 = 80.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gate {
    #[default]
    Voice,
    Open,
    Closed,
}

#[derive(Clone, Copy, Debug)]
pub struct TalkerDesc {
    pub bits: u32,
    pub loss: f32,
    pub gate: Gate,
    pub level: bool,
}

impl Default for TalkerDesc {
    fn default() -> Self {
        Self {
            bits: 24_000,
            loss: 0.1,
            gate: Gate::Voice,
            level: true,
        }
    }
}

struct Ears {
    rumble: [f32; 2],
    floor: f32,
    hold: u32,
    loud: u32,
}

pub struct Talker {
    encoder: OpusEncoder,
    level: bool,
    gate: Gate,
    pace: Pace,
    ears: Ears,
    frame: [f32; FRAME],
    filled: usize,
    before: [[f32; FRAME]; BEFORE],
    talking: bool,
    gain: f32,
    number: u16,
}

pub(crate) fn failed(error: opus_pure::Error) -> Error {
    Error::new("audio.voice", error.to_string())
}

impl Ears {
    fn clean(&mut self, frame: &mut [f32]) {
        let keep = (-std::f32::consts::TAU * RUMBLE / RATE).exp();
        let [last, mut out] = self.rumble;
        let mut last = last;
        for sample in frame {
            out = keep * (out + *sample - last);
            last = *sample;
            *sample = out;
        }
        self.rumble = [last, out];
    }

    fn hears(&mut self, loud: f32) -> bool {
        self.floor = if loud < self.floor {
            loud
        } else {
            (self.floor * 1.005).max(1e-5)
        };
        if loud > (self.floor * OPENS).max(QUIETEST) {
            self.loud += 1;
            if self.loud >= 2 {
                self.hold = HOLD;
            }
        } else {
            self.loud = 0;
        }
        let open = self.hold > 0;
        self.hold = self.hold.saturating_sub(1);
        open
    }
}

impl Talker {
    pub fn new(desc: TalkerDesc) -> Result<Self> {
        let mut encoder = OpusEncoder::new(RATE as i32, 1, Application::Voip).map_err(failed)?;
        encoder.bitrate_bps = desc.bits.clamp(8_000, 64_000) as i32;
        encoder.complexity = 5;
        encoder.use_inband_fec = desc.loss > 0.0;
        encoder.packet_loss_perc = (desc.loss.clamp(0.0, 0.5) * 100.0) as i32;
        encoder.signal_type = Some(Signal::Voice);
        encoder.max_bandwidth = Bandwidth::Superwideband;
        Ok(Self {
            encoder,
            level: desc.level,
            gate: desc.gate,
            pace: Pace::default(),
            ears: Ears {
                rumble: [0.0; 2],
                floor: 0.01,
                hold: 0,
                loud: 0,
            },
            frame: [0.0; FRAME],
            filled: 0,
            before: [[0.0; FRAME]; BEFORE],
            talking: false,
            gain: 1.0,
            number: 0,
        })
    }

    pub fn set_gate(&mut self, gate: Gate) {
        self.gate = gate;
    }

    pub fn is_talking(&self) -> bool {
        self.talking
    }

    pub fn hear(&mut self, samples: &[f32], rate: f32, mut send: impl FnMut(VoicePacket)) -> Result<()> {
        let step = (rate / RATE).clamp(0.05, 8.0);
        for sample in samples {
            let sample = if sample.is_finite() { *sample } else { 0.0 };
            self.pace.give(sample.clamp(-1.0, 1.0));
            while !self.pace.hungry() {
                self.frame[self.filled] = self.pace.take(step);
                self.filled += 1;
                if self.filled == FRAME {
                    self.filled = 0;
                    self.finish(&mut send)?;
                }
            }
        }
        Ok(())
    }

    fn finish(&mut self, send: &mut impl FnMut(VoicePacket)) -> Result<()> {
        let mut frame = self.frame;
        self.ears.clean(&mut frame);
        let loud = loudness(&frame);
        let heard = self.ears.hears(loud);
        let open = match self.gate {
            Gate::Voice => heard,
            Gate::Open => true,
            Gate::Closed => false,
        };
        if open && !self.talking {
            self.encoder.reset_state().map_err(failed)?;
            if self.gate == Gate::Voice {
                for mut earlier in self.before {
                    self.speak(&mut earlier, false, send)?;
                }
            }
        }
        if open || self.talking {
            if self.level && loud > self.ears.floor * OPENS {
                let wanted = (WANTED / loud.max(1e-4)).clamp(GAINS[0], GAINS[1]);
                self.gain += (wanted - self.gain) * if wanted < self.gain { 0.2 } else { 0.03 };
            }
            let mut spoken = frame;
            self.speak(&mut spoken, !open, send)?;
        }
        self.talking = open;
        self.before.rotate_left(1);
        self.before[BEFORE - 1] = frame;
        Ok(())
    }

    fn speak(&mut self, frame: &mut [f32], last: bool, send: &mut impl FnMut(VoicePacket)) -> Result<()> {
        if self.level {
            for sample in &mut *frame {
                let loud = *sample * self.gain;
                *sample = if loud.abs() > 0.5 {
                    loud.signum() * (0.5 + 0.5 * ((loud.abs() - 0.5) * 2.0).tanh())
                } else {
                    loud
                };
            }
        }
        let mut bytes = [0; MOST_VOICE_BYTES];
        bytes[..2].copy_from_slice(&self.number.to_le_bytes());
        bytes[2] = u8::from(last);
        let length = self
            .encoder
            .encode(frame, FRAME, &mut bytes[HEAD..])
            .map_err(failed)?;
        self.number = self.number.wrapping_add(1);
        if let Some(packet) = VoicePacket::new(&bytes[..HEAD + length]) {
            send(packet);
        }
        Ok(())
    }
}
