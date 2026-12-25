mod mouth;
mod recorded;
mod sound;

use sound::{Ear, FRAMES, Heard, misfits};

pub use mouth::Mouth;
pub use recorded::expressions;

const LEAD: f32 = 0.04;
const SMOOTH: usize = 2;
const QUIET: f32 = 0.004;
const GAP: usize = 16;
const UNSURE: [f32; 2] = [500.0, 1450.0];
const SHARP: f32 = 0.35;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Viseme {
    Open,
    Middle,
    Wide,
    Round,
    Narrow,
    Closed,
    Hiss,
}

pub type Visemes = [f32; Viseme::ALL.len()];

pub struct Speech {
    moments: Vec<Visemes>,
}

impl Viseme {
    pub const ALL: [Self; 7] = [
        Self::Open,
        Self::Middle,
        Self::Wide,
        Self::Round,
        Self::Narrow,
        Self::Closed,
        Self::Hiss,
    ];
}

impl Speech {
    pub fn new(samples: &[f32], rate: f32) -> Self {
        let heard = Ear::new(rate).hear(samples);
        let peak = heard.iter().map(|sound| sound.level).fold(0.0, f32::max);
        let loud: Vec<f32> = heard
            .iter()
            .map(|sound| {
                if peak < QUIET || sound.level < QUIET {
                    0.0
                } else {
                    (1.0 + (sound.level / peak).log10() / 1.6).clamp(0.0, 1.0)
                }
            })
            .collect();
        let throat = throat(&heard, &loud);
        let mut raw: Vec<Visemes> = heard
            .iter()
            .zip(&loud)
            .map(|(sound, loud)| {
                let mut shapes = [0.0; 7];
                let away = misfits(sound.formants.unwrap_or(UNSURE.map(|side| side * throat)), throat);
                let nearest = away.iter().copied().fold(f32::INFINITY, f32::min);
                let shares = away.map(|away| ((nearest - away) / SHARP).exp());
                let whole: f32 = shares.iter().sum();
                let voiced = loud * (1.0 - sound.hiss);
                for (shape, share) in shapes.iter_mut().zip(shares) {
                    *shape = voiced * share / whole;
                }
                shapes[Viseme::Hiss as usize] = loud * sound.hiss;
                shapes
            })
            .collect();
        close_gaps(&loud, &mut raw);
        let last = raw.len().saturating_sub(1);
        let moments = (0..raw.len())
            .map(|index| {
                let near = &raw[index.saturating_sub(SMOOTH)..=(index + SMOOTH).min(last)];
                std::array::from_fn(|shape| {
                    near.iter().map(|one| one[shape]).sum::<f32>() / near.len() as f32
                })
            })
            .collect();
        Self { moments }
    }

    pub fn seconds(&self) -> f32 {
        self.moments.len() as f32 / FRAMES
    }

    pub fn at(&self, time: f32) -> Visemes {
        let place = (time + LEAD) * FRAMES;
        if place < 0.0 || place >= self.moments.len() as f32 {
            return [0.0; 7];
        }
        let index = place as usize;
        let from = self.moments[index];
        let to = self.moments.get(index + 1).copied().unwrap_or_default();
        std::array::from_fn(|shape| from[shape] + (to[shape] - from[shape]) * place.fract())
    }
}

fn throat(heard: &[Heard], loud: &[f32]) -> f32 {
    let voiced = heard
        .iter()
        .zip(loud)
        .filter(|(sound, loud)| **loud > 0.5 && sound.pitch > 0.0);
    let mut pitches: Vec<f32> = voiced.map(|(sound, _)| sound.pitch).collect();
    pitches.sort_unstable_by(f32::total_cmp);
    let middle = pitches.get(pitches.len() / 2).copied().unwrap_or(0.0);
    0.97 + ((middle - 125.0) / 85.0).clamp(0.0, 2.0) * 0.19
}

fn close_gaps(loud: &[f32], raw: &mut [Visemes]) {
    let mut index = 0;
    while index < loud.len() {
        let end = loud[index..]
            .iter()
            .position(|loud| *loud > 0.3)
            .map_or(loud.len(), |length| index + length);
        let inside = index > 0 && end < loud.len();
        if inside && (3..=GAP).contains(&(end - index)) {
            for shapes in &mut raw[index..end] {
                *shapes = [0.0; 7];
                shapes[Viseme::Closed as usize] = 1.0;
            }
        }
        index = end + 1;
    }
}

#[cfg(test)]
mod tests;
