use super::BLOCK;
use super::ear::{Ear, SHADOW_EDGE};
use super::tape::weights;
use std::f32::consts::{PI, SQRT_2};
use thrust_core::math::Vec4;

pub(super) const LANES: usize = 4;
pub(super) const REACH: usize = 136;
const LINE: usize = REACH + BLOCK;
pub(super) type Sides = [[f32; BLOCK]; 2];

const QUIET: Vec4 = Vec4::splat(1e-18);
const NOTCH_WIDTH: f32 = 0.35;
const REAR_EDGE: f32 = 4000.0;

#[derive(Clone, Copy, Default)]
pub(super) struct Knobs {
    pub gain: f32,
    pub send: f32,
    pub rear: f32,
    pub depth: f32,
    pub ears: [Ear; 2],
    pub live: bool,
}

#[derive(Clone, Copy, Default)]
struct Ramp {
    value: Vec4,
    step: Vec4,
}

#[derive(Clone, Copy, Default)]
struct Swing {
    first: Vec4,
    second: Vec4,
    third: Vec4,
    damping: Vec4,
}

#[derive(Clone, Copy, Default)]
struct Pair {
    band: Vec4,
    low: Vec4,
}

pub(super) struct Bank {
    pub input: [[f32; BLOCK]; LANES],
    lines: [[[f32; LINE]; 2]; LANES],
    tuned: [[f32; 2]; LANES],
    muffle: Swing,
    notch: Swing,
    muffled: Pair,
    notched: Pair,
    rear: Vec4,
    shadow: Vec4,
}

impl Ramp {
    fn new(knobs: &[[Knobs; 2]; LANES], pick: impl Fn(&Knobs) -> f32) -> Self {
        let value = Vec4::from_array(knobs.each_ref().map(|pair| pick(&pair[0])));
        let end = Vec4::from_array(knobs.each_ref().map(|pair| pick(&pair[1])));
        Self {
            value,
            step: (end - value) / BLOCK as f32,
        }
    }

    #[inline(always)]
    fn next(&mut self) -> Vec4 {
        self.value += self.step;
        self.value
    }
}

impl Swing {
    fn tune(&mut self, lane: usize, frequency: f32, damping: f32, rate: f32) {
        let g = (PI * (frequency / rate).clamp(1e-4, 0.45)).tan();
        let first = 1.0 / (1.0 + g * (g + damping));
        self.first[lane] = first;
        self.second[lane] = g * first;
        self.third[lane] = g * g * first;
        self.damping[lane] = damping;
    }

    #[inline(always)]
    fn step(&self, state: &mut Pair, input: Vec4) -> Pair {
        let difference = input - state.low;
        let band = self.first * state.band + self.second * difference;
        let low = state.low + self.second * state.band + self.third * difference;
        state.band = band + band - state.band;
        state.low = low + low - state.low;
        Pair { band, low }
    }
}

impl Bank {
    pub fn new() -> Self {
        Self {
            input: [[0.0; BLOCK]; LANES],
            lines: [[[0.0; LINE]; 2]; LANES],
            tuned: [[0.0; 2]; LANES],
            muffle: Swing::default(),
            notch: Swing::default(),
            muffled: Pair::default(),
            notched: Pair::default(),
            rear: Vec4::ZERO,
            shadow: Vec4::ZERO,
        }
    }

    pub fn clear(&mut self, lane: usize) {
        self.lines[lane] = [[0.0; LINE]; 2];
        self.tuned[lane] = [0.0; 2];
        for state in [
            &mut self.muffled.band,
            &mut self.muffled.low,
            &mut self.notched.band,
            &mut self.notched.low,
            &mut self.rear,
            &mut self.shadow,
        ] {
            state[lane] = 0.0;
        }
    }

    pub fn tune(&mut self, lane: usize, cutoff: f32, notch: f32, rate: f32) {
        let [old_cutoff, old_notch] = self.tuned[lane];
        if (cutoff - old_cutoff).abs() > old_cutoff * 0.002 {
            self.muffle.tune(lane, cutoff, SQRT_2, rate);
            self.tuned[lane][0] = cutoff;
        }
        if (notch - old_notch).abs() > old_notch * 0.002 {
            self.notch.tune(lane, notch, NOTCH_WIDTH, rate);
            self.tuned[lane][1] = notch;
        }
    }

    pub fn play(
        &mut self,
        knobs: &[[Knobs; 2]; LANES],
        rate: f32,
        out: &mut Sides,
        sent: &mut [Vec4; BLOCK],
    ) {
        let mut gain = Ramp::new(knobs, |knobs| knobs.gain);
        let mut send = Ramp::new(knobs, |knobs| knobs.send);
        let mut rear = Ramp::new(knobs, |knobs| knobs.rear);
        let mut depth = Ramp::new(knobs, |knobs| knobs.depth * NOTCH_WIDTH);
        let mut near = [0, 1].map(|side| Ramp::new(knobs, |knobs| knobs.ears[side].treble));
        let rear_pull = Vec4::splat(pull(REAR_EDGE, rate));
        let shadow_pull = Vec4::splat(pull(SHADOW_EDGE, rate));
        let mut heard = [[Vec4::ZERO; BLOCK]; 2];
        let (mut muffled, mut notched) = (self.muffled, self.notched);
        let (mut behind, mut shadow) = (self.rear, self.shadow);
        let [a, b, c, d] = &self.input;
        for time in 0..BLOCK {
            let input = Vec4::new(a[time], b[time], c[time], d[time]) + QUIET;
            let dull = self.muffle.step(&mut muffled, input).low;
            sent[time] += dull * send.next();
            let dull = dull * gain.next();
            let shaped = dull - self.notch.step(&mut notched, dull).band * depth.next();
            behind += (shaped - behind) * rear_pull;
            let shaped = behind + (shaped - behind) * rear.next();
            shadow += (shaped - shadow) * shadow_pull;
            let treble = shaped - shadow;
            heard[0][time] = shadow + treble * near[0].next();
            heard[1][time] = shadow + treble * near[1].next();
        }
        (self.muffled, self.notched) = (muffled, notched);
        (self.rear, self.shadow) = (behind, shadow);
        for (lane, (lines, pair)) in self.lines.iter_mut().zip(knobs).enumerate() {
            for (side, line) in lines.iter_mut().enumerate() {
                line.copy_within(BLOCK.., 0);
                for (slot, all) in line[REACH..].iter_mut().zip(&heard[side]) {
                    *slot = all.to_array()[lane];
                }
                if pair[1].live {
                    late(
                        line,
                        pair.map(|knobs| knobs.ears[side].delay * rate),
                        &mut out[side],
                    );
                }
            }
        }
    }
}

pub(super) fn pull(frequency: f32, rate: f32) -> f32 {
    1.0 - (-2.0 * PI * frequency / rate).exp()
}

fn late(line: &[f32; LINE], delays: [f32; 2], out: &mut [f32; BLOCK]) {
    let [from, to] = delays.map(|delay| delay.clamp(0.0, (REACH - 4) as f32));
    let start = REACH as f32 - 3.0;
    if (from - to).abs() < 1e-3 {
        let place = start - to;
        let base = place as usize;
        let [a, b, c, d] = weights(place - base as f32);
        for (sample, taps) in out.iter_mut().zip(line[base..].windows(4)) {
            *sample += taps[0] * a + taps[1] * b + taps[2] * c + taps[3] * d;
        }
        return;
    }
    let step = (from - to) / BLOCK as f32;
    let place = |time: usize| start - from + step * (time + 1) as f32;
    let mut time = 0;
    while time < BLOCK {
        let whole = place(time).floor();
        let edge = if step > 0.0 { whole + 1.0 } else { whole };
        let more = ((edge - place(time)) / step).ceil().max(1.0) as usize;
        let count = more.min(BLOCK - time);
        let first = place(time) - whole;
        let base = whole as usize + time;
        let taps = line[base..].windows(4);
        for ((index, sample), taps) in out[time..time + count].iter_mut().enumerate().zip(taps) {
            let share = first + step * index as i32 as f32;
            let [a, b, c, d] = weights(share);
            *sample += taps[0] * a + taps[1] * b + taps[2] * c + taps[3] * d;
        }
        time += count;
    }
}
