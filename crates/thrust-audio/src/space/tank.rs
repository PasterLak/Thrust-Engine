use super::bank::{Sides, pull};
use super::{BLOCK, Room};
use std::array::from_fn;
use thrust_core::math::Vec4;

const LINES: usize = 8;
const LENGTHS: [usize; LINES] = [1433, 1801, 2111, 2473, 2903, 3361, 3821, 4391];
const SPREAD: [usize; 4] = [149, 211, 293, 421];
const SPREAD_SHARE: f32 = 0.6;
const SPLIT: f32 = 1800.0;
const LEFT: [Vec4; 2] = [Vec4::new(1.0, 1.0, -1.0, -1.0), Vec4::new(1.0, 1.0, -1.0, -1.0)];
const RIGHT: [Vec4; 2] = [Vec4::new(1.0, -1.0, 1.0, -1.0), Vec4::new(1.0, -1.0, 1.0, -1.0)];
const QUIET: f32 = 1e-18;

struct Ring {
    samples: Vec<f32>,
    head: usize,
}

pub(super) struct Tank {
    spread: [Ring; SPREAD.len()],
    lines: [Ring; LINES],
    dull: [Vec4; 2],
    keep: [[Vec4; 2]; 2],
    wet: f32,
    rate: f32,
}

impl Ring {
    fn new(length: usize) -> Self {
        Self {
            samples: vec![0.0; length],
            head: 0,
        }
    }

    fn read(&self) -> [f32; BLOCK] {
        let mut out = [0.0; BLOCK];
        let first = (self.samples.len() - self.head).min(BLOCK);
        out[..first].copy_from_slice(&self.samples[self.head..self.head + first]);
        out[first..].copy_from_slice(&self.samples[..BLOCK - first]);
        out
    }

    fn write(&mut self, samples: &[f32; BLOCK]) {
        let first = (self.samples.len() - self.head).min(BLOCK);
        self.samples[self.head..self.head + first].copy_from_slice(&samples[..first]);
        self.samples[..BLOCK - first].copy_from_slice(&samples[first..]);
        self.head = (self.head + BLOCK) % self.samples.len();
    }
}

impl Tank {
    pub fn new() -> Self {
        Self {
            spread: SPREAD.map(Ring::new),
            lines: LENGTHS.map(Ring::new),
            dull: [Vec4::ZERO; 2],
            keep: [[Vec4::ZERO; 2]; 2],
            wet: 0.0,
            rate: 0.0,
        }
    }

    pub fn bytes(&self) -> usize {
        let rings = self.spread.iter().chain(&self.lines);
        rings.map(|ring| ring.samples.len() * size_of::<f32>()).sum()
    }

    fn keep(room: &Room, rate: f32) -> [[Vec4; 2]; 2] {
        room.decay.map(|seconds| {
            let gains: [f32; LINES] =
                LENGTHS.map(|length| 10f32.powf(-3.0 * length as f32 / (rate * seconds.max(0.05))));
            [Vec4::from_slice(&gains[..4]), Vec4::from_slice(&gains[4..])]
        })
    }

    pub fn play(&mut self, sent: &[f32; BLOCK], room: &Room, rate: f32, out: &mut Sides) {
        let target = Self::keep(room, rate);
        if self.rate != rate {
            (self.keep, self.rate) = (target, rate);
        }
        let lost: f32 = target[0]
            .iter()
            .map(|half| (Vec4::ONE - *half * *half).element_sum())
            .sum::<f32>()
            / LINES as f32;
        let wet = room.wet * lost.max(0.0).sqrt();
        let share = 1.0 / BLOCK as f32;
        let steps: [[Vec4; 2]; 2] =
            from_fn(|band| from_fn(|half| (target[band][half] - self.keep[band][half]) * share));
        let wet_step = (wet - self.wet) * share;

        let mut input = *sent;
        for ring in &mut self.spread {
            let late = ring.read();
            let mut kept = [0.0; BLOCK];
            for time in 0..BLOCK {
                kept[time] = input[time] + QUIET - SPREAD_SHARE * late[time];
                input[time] = late[time] + SPREAD_SHARE * kept[time];
            }
            ring.write(&kept);
        }

        let late: [[f32; BLOCK]; LINES] = from_fn(|line| self.lines[line].read());
        let mut back = [[0.0; BLOCK]; LINES];
        let pull = pull(SPLIT, rate);
        for time in 0..BLOCK {
            let mut taps: [Vec4; 2] =
                from_fn(|half| Vec4::from_array(from_fn(|lane| late[half * 4 + lane][time])));
            for (half, tap) in taps.iter_mut().enumerate() {
                self.keep[0][half] += steps[0][half];
                self.keep[1][half] += steps[1][half];
                self.dull[half] += (*tap - self.dull[half]) * pull;
                *tap = self.dull[half] * self.keep[0][half] + (*tap - self.dull[half]) * self.keep[1][half];
            }
            self.wet += wet_step;
            out[0][time] += (taps[0].dot(LEFT[0]) + taps[1].dot(LEFT[1])) * self.wet;
            out[1][time] += (taps[0].dot(RIGHT[0]) + taps[1].dot(RIGHT[1])) * self.wet;
            let shared = (taps[0].element_sum() + taps[1].element_sum()) * (2.0 / LINES as f32);
            let fresh = Vec4::splat(input[time] * 0.353_553_4 - shared);
            for (half, tap) in taps.iter().enumerate() {
                let next = (*tap + fresh).to_array();
                for (lane, value) in next.into_iter().enumerate() {
                    back[half * 4 + lane][time] = value;
                }
            }
        }
        for (ring, samples) in self.lines.iter_mut().zip(&back) {
            ring.write(samples);
        }
    }
}
