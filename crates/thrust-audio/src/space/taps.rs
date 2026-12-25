use super::bank::{Sides, pull};
use super::ear::{Ears, SOUND_SPEED};
use super::{BLOCK, Bounce, TAPS};

const LINE: usize = 8192;
const JUMP: f32 = 0.002;
const LEVEL: f32 = 0.7;
const TREBLE_EDGE: f32 = 3000.0;

#[derive(Clone, Copy, Default)]
struct Tap {
    delays: [f32; 2],
    gains: [f32; 2],
}

pub(super) struct Taps {
    line: Vec<f32>,
    head: usize,
    dull: f32,
    taps: [Tap; TAPS],
}

impl Taps {
    pub fn new() -> Self {
        Self {
            line: vec![0.0; LINE],
            head: 0,
            dull: 0.0,
            taps: [Tap::default(); TAPS],
        }
    }

    pub fn bytes(&self) -> usize {
        self.line.len() * size_of::<f32>()
    }

    pub fn play(
        &mut self,
        sent: &[f32; BLOCK],
        bounces: &[Bounce; TAPS],
        ears: &Ears,
        rate: f32,
        out: &mut Sides,
    ) {
        let pull = pull(TREBLE_EDGE, rate);
        for (slot, sample) in self.line[self.head..self.head + BLOCK].iter_mut().zip(sent) {
            self.dull += (sample - self.dull) * pull;
            *slot = self.dull + (sample - self.dull) * 0.5;
        }
        let longest = (LINE - 2 * BLOCK) as f32 / rate;
        for (tap, bounce) in self.taps.iter_mut().zip(bounces) {
            let pair = ears.pair(bounce.way);
            let common = 2.0 * bounce.distance / SOUND_SPEED;
            let level = LEVEL * bounce.level / (1.0 + 2.0 * bounce.distance);
            for (side, ear) in pair.iter().enumerate() {
                let old = tap.gains[side];
                let mut goal = level * (0.6 + 0.4 * ear.treble.min(1.0));
                let wanted = common + ear.delay;
                if wanted > longest {
                    goal = 0.0;
                }
                let from = tap.delays[side];
                let mut to = from;
                if (wanted - from).abs() < JUMP && wanted <= longest {
                    to += (wanted - from) * 0.15;
                } else if old < 1e-3 {
                    tap.delays[side] = wanted.min(longest);
                    continue;
                } else {
                    goal = 0.0;
                }
                let gain = old + (goal - old) * 0.2;
                let gain = if gain < 5e-4 && goal == 0.0 { 0.0 } else { gain };
                tap.gains[side] = gain;
                tap.delays[side] = to;
                if old == 0.0 && gain == 0.0 {
                    continue;
                }
                let grow = (gain - old) / BLOCK as f32;
                let slide = (to - from) * rate / BLOCK as f32;
                let start = (self.head + LINE) as f32 - 1.0 - from * rate;
                for (time, sample) in out[side].iter_mut().enumerate() {
                    let count = (time + 1) as f32;
                    let place = start + count - 1.0 - slide * count;
                    let base = place as usize;
                    let share = place - base as f32;
                    let a = self.line[base % LINE];
                    let b = self.line[(base + 1) % LINE];
                    *sample += (a + (b - a) * share) * (old + grow * count);
                }
            }
        }
        self.head = (self.head + BLOCK) % LINE;
    }
}
