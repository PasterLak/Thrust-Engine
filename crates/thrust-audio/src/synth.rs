use crate::Frame;
use std::f32::consts::{PI, TAU};

pub struct Noise(u32);

impl Noise {
    pub fn new(seed: u32) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9) | 1)
    }

    pub fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1 << 24) as f32
    }

    pub fn sample(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }

    pub fn range(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.unit()
    }
}

#[derive(Default)]
pub struct Filter {
    band: f32,
    low: f32,
    gains: [f32; 3],
    damping: f32,
}

impl Filter {
    pub fn tune(&mut self, frequency: f32, resonance: f32, rate: f32) {
        let g = (PI * (frequency / rate).clamp(1e-5, 0.45)).tan();
        self.damping = 1.0 / resonance.max(0.1);
        let first = 1.0 / (1.0 + g * (g + self.damping));
        self.gains = [first, g * first, g * g * first];
    }

    fn step(&mut self, input: f32) -> (f32, f32) {
        let difference = input - self.low;
        let band = self.gains[0] * self.band + self.gains[1] * difference;
        let low = self.low + self.gains[1] * self.band + self.gains[2] * difference;
        self.band = 2.0 * band - self.band;
        self.low = 2.0 * low - self.low;
        (low, band)
    }

    pub fn low(&mut self, input: f32) -> f32 {
        self.step(input).0
    }

    pub fn band(&mut self, input: f32) -> f32 {
        self.step(input).1 * self.damping
    }

    pub fn high(&mut self, input: f32) -> f32 {
        let (low, band) = self.step(input);
        input - self.damping * band - low
    }
}

#[derive(Default)]
pub struct Glide(f32);

impl Glide {
    pub fn toward(&mut self, target: f32, seconds: f32, rate: f32) -> f32 {
        self.0 += (target - self.0) * (1.0 / (seconds * rate)).min(1.0);
        self.0
    }

    pub fn value(&self) -> f32 {
        self.0
    }
}

#[derive(Default)]
pub struct Decay(f32);

impl Decay {
    pub fn strike(&mut self, level: f32) {
        self.0 = level;
    }

    pub fn sample(&mut self, seconds: f32, rate: f32) -> f32 {
        let level = self.0;
        self.0 -= self.0 * (1.0 / (seconds * rate)).min(1.0);
        if self.0 < 1e-6 {
            self.0 = 0.0;
        }
        level
    }

    pub fn silent(&self) -> bool {
        self.0 == 0.0
    }
}

#[derive(Default)]
pub struct Sine(f32);

impl Sine {
    pub fn sample(&mut self, frequency: f32, rate: f32) -> f32 {
        self.0 = (self.0 + frequency / rate).fract();
        (self.0 * TAU).sin()
    }
}

const LINES: [usize; 4] = [4813, 6421, 8929, 11927];

pub struct Echo {
    lines: [Vec<f32>; 4],
    heads: [usize; 4],
    dull: [f32; 4],
    keep: f32,
}

impl Echo {
    pub fn new(keep: f32) -> Self {
        Self {
            lines: LINES.map(|length| vec![0.0; length]),
            heads: [0; 4],
            dull: [0.0; 4],
            keep,
        }
    }

    pub fn sample(&mut self, input: f32) -> Frame {
        let mut taps = [0.0; 4];
        for (index, tap) in taps.iter_mut().enumerate() {
            self.dull[index] += (self.lines[index][self.heads[index]] - self.dull[index]) * 0.35;
            *tap = self.dull[index];
        }
        let half = taps.iter().sum::<f32>() * 0.5;
        for (index, tap) in taps.iter().enumerate() {
            self.lines[index][self.heads[index]] = input + (tap - half) * self.keep;
            self.heads[index] = (self.heads[index] + 1) % LINES[index];
        }
        [taps[0] + taps[2], taps[1] + taps[3]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48000.0;

    fn power(mut signal: impl FnMut() -> f32) -> f32 {
        (0..48000).map(|_| signal().powi(2)).sum::<f32>() / 48000.0
    }

    #[test]
    fn filters_separate_low_and_high_tones() {
        let measure = |tone: f32, pick: fn(&mut Filter, f32) -> f32| {
            let mut filter = Filter::default();
            filter.tune(1000.0, 0.7, RATE);
            let mut sine = Sine::default();
            power(|| pick(&mut filter, sine.sample(tone, RATE)))
        };
        assert!(measure(100.0, Filter::low) > 100.0 * measure(8000.0, Filter::low));
        assert!(measure(8000.0, Filter::high) > 100.0 * measure(100.0, Filter::high));
        assert!(measure(1000.0, Filter::band) > 10.0 * measure(8000.0, Filter::band));
    }

    #[test]
    fn echo_fades_to_silence() {
        let mut echo = Echo::new(0.8);
        echo.sample(1.0);
        let early = power(|| echo.sample(0.0)[0]);
        for _ in 0..15 * 48000 {
            echo.sample(0.0);
        }
        let late = power(|| echo.sample(0.0)[0]);
        assert!(early > 0.0 && late < early * 1e-6);
    }
}
