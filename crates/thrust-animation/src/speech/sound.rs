use super::Viseme;
use std::f32::consts::{PI, TAU};

pub const FRAMES: f32 = 100.0;
pub const VOICED: usize = 6;
const TARGET: f32 = 10_000.0;
const WINDOW: f32 = 0.025;
const ORDER: usize = 12;
const TAPS: usize = 10;
const TILT: f32 = 0.95;
const PITCHES: [f32; 2] = [75.0, 400.0];
const LOWEST: f32 = 150.0;
const APART: f32 = 150.0;
const WIDEST: f32 = 500.0;
const TURNS: usize = 30;
const VOICES: [(Viseme, [f32; 2]); 12] = [
    (Viseme::Open, [730.0, 1090.0]),
    (Viseme::Open, [760.0, 1350.0]),
    (Viseme::Middle, [530.0, 1840.0]),
    (Viseme::Middle, [660.0, 1700.0]),
    (Viseme::Wide, [280.0, 2250.0]),
    (Viseme::Wide, [390.0, 1990.0]),
    (Viseme::Round, [570.0, 840.0]),
    (Viseme::Round, [570.0, 1080.0]),
    (Viseme::Narrow, [310.0, 870.0]),
    (Viseme::Narrow, [310.0, 1350.0]),
    (Viseme::Closed, [205.0, 1150.0]),
    (Viseme::Closed, [205.0, 1600.0]),
];

#[derive(Clone, Copy, Debug)]
pub struct Heard {
    pub level: f32,
    pub hiss: f32,
    pub pitch: f32,
    pub formants: Option<[f32; 2]>,
}

pub struct Ear {
    step: usize,
    rate: f32,
    filter: Vec<f32>,
    window: Vec<f32>,
}

fn power(part: &[f32]) -> f32 {
    part.iter().map(|one| one * one).sum::<f32>() / part.len().max(1) as f32
}

fn roughness(part: &[f32]) -> f32 {
    let pairs = part.windows(2).map(|pair| (pair[1] - pair[0]).powi(2));
    pairs.sum::<f32>() / part.len().max(1) as f32
}

fn times([a, b]: [f64; 2], [c, d]: [f64; 2]) -> [f64; 2] {
    [a * c - b * d, a * d + b * c]
}

fn over(top: [f64; 2], [c, d]: [f64; 2]) -> [f64; 2] {
    let square = (c * c + d * d).max(1e-30);
    times(top, [c / square, -d / square])
}

fn roots(parts: &[f32; ORDER]) -> [[f64; 2]; ORDER] {
    let mut found = [[1.0, 0.0]; ORDER];
    for index in 1..ORDER {
        found[index] = times(found[index - 1], [0.4, 0.9]);
    }
    for _ in 0..TURNS {
        for index in 0..ORDER {
            let own = found[index];
            let value = parts.iter().fold([1.0, 0.0], |value, part| {
                let [real, other] = times(value, own);
                [real - f64::from(*part), other]
            });
            let others = found.iter().enumerate().filter(|(other, _)| *other != index);
            let below = others.fold([1.0, 0.0], |below, (_, other)| {
                times(below, [own[0] - other[0], own[1] - other[1]])
            });
            let step = over(value, below);
            found[index] = [own[0] - step[0], own[1] - step[1]];
        }
    }
    found
}

pub fn misfits([first, second]: [f32; 2], throat: f32) -> [f32; VOICED] {
    let mut nearest = [f32::INFINITY; VOICED];
    for (viseme, formants) in VOICES {
        let one = (first / (formants[0] * throat)).ln() * 4.0;
        let two = (second / (formants[1] * throat)).ln() * 5.0;
        let nearest = &mut nearest[viseme as usize];
        *nearest = nearest.min(one.hypot(two));
    }
    nearest
}

impl Ear {
    pub fn new(rate: f32) -> Self {
        let step = (rate / TARGET).round().max(1.0) as usize;
        let low = rate / step as f32;
        let half = (TAPS * step / 2) as i32;
        let cut = 0.45 / step as f32;
        let mut filter: Vec<f32> = (-half..=half)
            .map(|index| {
                let at = index as f32;
                let wave = if index == 0 {
                    2.0 * cut
                } else {
                    (TAU * cut * at).sin() / (PI * at)
                };
                wave * (0.54 + 0.46 * (PI * at / (half as f32 + 1.0)).cos())
            })
            .collect();
        let whole: f32 = filter.iter().sum();
        filter.iter_mut().for_each(|tap| *tap /= whole);
        let length = (low * WINDOW) as usize;
        let window = |index| 0.54 - 0.46 * (TAU * index as f32 / (length - 1) as f32).cos();
        Self {
            step,
            rate: low,
            filter,
            window: (0..length).map(window).collect(),
        }
    }

    pub fn hear(&self, samples: &[f32]) -> Vec<Heard> {
        let half = self.filter.len() / 2;
        let count = samples.len() / self.step;
        let sound = |index: usize| {
            let taps = self.filter.iter().enumerate();
            let taps = taps.map(|(tap, weight)| {
                let at = (index * self.step + tap).checked_sub(half);
                at.and_then(|at| samples.get(at)).copied().unwrap_or(0.0) * weight
            });
            taps.sum()
        };
        let low: Vec<f32> = (0..count).map(sound).collect();
        let frames = (count as f32 / self.rate * FRAMES) as usize;
        let listen = |frame: usize| {
            let middle = (frame as f32 + 0.5) / FRAMES;
            let from = ((middle - WINDOW * 0.5) * self.rate).max(0.0) as usize;
            let until = (from + self.window.len()).min(count);
            let whole = &samples[from * self.step..until * self.step];
            self.listen(&low[from..until], whole)
        };
        (0..frames).map(listen).collect()
    }

    fn listen(&self, near: &[f32], whole: &[f32]) -> Heard {
        let (all, below) = (power(whole), power(near));
        let above = ((all - below) / all.max(1e-12)).max(0.0);
        let rough = roughness(near) / below.max(1e-12);
        Heard {
            level: all.sqrt(),
            hiss: ((above - 0.25) / 0.35).max((rough - 1.1) / 0.6).clamp(0.0, 1.0),
            pitch: self.pitch(near),
            formants: (below > 1e-9).then(|| self.formants(near)).flatten(),
        }
    }

    fn pitch(&self, near: &[f32]) -> f32 {
        let own: f32 = near.iter().map(|one| one * one).sum();
        let [slow, fast] = PITCHES.map(|pitch| (self.rate / pitch) as usize);
        let alike = |lag: usize| {
            let pairs = near.iter().zip(&near[lag.min(near.len())..]);
            pairs.map(|(one, two)| one * two).sum::<f32>() / own.max(1e-9)
        };
        let lags = (fast..=slow).map(|lag| (lag, alike(lag)));
        let best = lags.fold(
            (0, 0.35),
            |best, one| if one.1 > best.1 * 1.02 { one } else { best },
        );
        if best.0 > 0 {
            self.rate / best.0 as f32
        } else {
            0.0
        }
    }

    fn formants(&self, near: &[f32]) -> Option<[f32; 2]> {
        let mut lags = [0.0; ORDER + 1];
        let mut past = [0.0; ORDER + 1];
        let mut last = 0.0;
        for (one, window) in near.iter().zip(&self.window) {
            past.copy_within(0..ORDER, 1);
            past[0] = (one - TILT * last) * window;
            last = *one;
            for (lag, old) in lags.iter_mut().zip(past) {
                *lag += old * past[0];
            }
        }
        let mut found: Vec<f32> = roots(&predict(&lags))
            .iter()
            .filter(|root| root[1] > 0.0)
            .filter_map(|root| {
                let hertz = root[1].atan2(root[0]) as f32 * self.rate / TAU;
                let wide = -(root[0].hypot(root[1]).ln() as f32) * self.rate / PI;
                (hertz > LOWEST && wide < WIDEST).then_some(hertz)
            })
            .collect();
        found.sort_unstable_by(f32::total_cmp);
        let first = *found.first()?;
        let second = found.iter().find(|hertz| **hertz > first + APART)?;
        Some([first, *second])
    }
}

fn predict(lags: &[f32; ORDER + 1]) -> [f32; ORDER] {
    let mut left = lags[0] * 1.0001 + 1e-9;
    let mut parts = [0.0f32; ORDER];
    for order in 0..ORDER {
        let past: f32 = (0..order).map(|index| parts[index] * lags[order - index]).sum();
        let turn = (lags[order + 1] - past) / left;
        let old = parts;
        parts[order] = turn;
        for index in 0..order {
            parts[index] = old[index] - turn * old[order - 1 - index];
        }
        left *= 1.0 - turn * turn;
    }
    parts
}
