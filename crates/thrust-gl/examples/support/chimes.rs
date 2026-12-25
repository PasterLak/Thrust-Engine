use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use thrust_audio::{Decay, Echo, Filter, Frame, Noise, Sine, Source};

const TONES: [f32; 6] = [523.3, 587.3, 659.3, 784.0, 880.0, 1046.5];
const LOUDNESS: f32 = 0.25;

#[derive(Clone, Default)]
pub struct Bell(Arc<AtomicU32>);

pub struct Chimes {
    bell: Bell,
    heard: u32,
    tone: Sine,
    level: Decay,
    echo: Echo,
    wind: Noise,
    air: Filter,
}

impl Bell {
    pub fn ring(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

impl Chimes {
    pub fn new(bell: Bell) -> Self {
        Self {
            bell,
            heard: 0,
            tone: Sine::default(),
            level: Decay::default(),
            echo: Echo::new(0.5),
            wind: Noise::new(7),
            air: Filter::default(),
        }
    }
}

impl Source for Chimes {
    fn fill(&mut self, frames: &mut [Frame], rate: f32) {
        let rung = self.bell.0.load(Ordering::Relaxed);
        if rung != self.heard {
            self.heard = rung;
            self.level.strike(LOUDNESS);
        }
        let pitch = TONES[self.heard as usize % TONES.len()];
        self.air.tune(300.0, 0.6, rate);
        for frame in frames {
            let chime = self.tone.sample(pitch, rate) * self.level.sample(0.6, rate);
            let wind = self.air.low(self.wind.sample()) * 0.05;
            let [left, right] = self.echo.sample(chime);
            *frame = [left, right].map(|side| side * 0.4 + chime + wind);
        }
    }
}
