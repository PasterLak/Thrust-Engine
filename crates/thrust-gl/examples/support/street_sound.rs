use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use thrust_audio::{
    Boxes, Decay, Filter, Frame, Limits, Material, Mixer, Noise, Output, Sine, Sound, Source, Space, Stream,
};
use thrust_core::Result;
use thrust_core::math::{Quat, Vec3, vec3};
use thrust_platform::Instant;
use thrust_spatial::Aabb;

const BELL: f32 = 740.0;
const PROOF: u32 = 40;

#[derive(Default)]
struct Meter {
    blocks: AtomicU32,
    microseconds: AtomicU32,
    frames: AtomicU32,
    rate: AtomicU32,
    peak: AtomicU32,
}

struct Wind {
    noise: Noise,
    body: Filter,
    sway: Sine,
}

struct Bell {
    time: f32,
    tones: [Sine; 3],
    level: Decay,
}

struct Measured {
    mixer: Mixer,
    meter: Arc<Meter>,
}

pub struct StreetSound {
    _output: Output,
    space: Space,
    ground: Boxes,
    meter: Arc<Meter>,
    told: bool,
}

impl Source for Wind {
    fn fill(&mut self, frames: &mut [Frame], rate: f32) {
        self.body.tune(320.0, 0.6, rate);
        for frame in frames {
            let sway = 0.6 + 0.4 * self.sway.sample(0.13, rate);
            *frame = [self.body.low(self.noise.sample()) * sway * 0.05; 2];
        }
    }
}

impl Stream for Bell {
    fn fill(&mut self, samples: &mut [f32], rate: f32) -> bool {
        for sample in samples {
            self.time -= 1.0 / rate;
            if self.time < 0.0 {
                self.time = 2.5;
                self.level.strike(0.5);
            }
            let [low, middle, high] = &mut self.tones;
            let tone = low.sample(BELL, rate) + middle.sample(BELL * 2.76, rate) * 0.5;
            *sample = (tone + high.sample(BELL * 5.4, rate) * 0.2) * self.level.sample(0.5, rate);
        }
        true
    }
}

impl Source for Measured {
    fn fill(&mut self, frames: &mut [Frame], rate: f32) {
        let start = Instant::now();
        self.mixer.fill(frames, rate);
        let spent = start.elapsed().as_micros() as u32;
        let peak = frames.iter().fold(0.0f32, |peak, [left, right]| {
            peak.max(left.abs()).max(right.abs())
        });
        self.meter.peak.fetch_max((peak * 1000.0) as u32, Relaxed);
        self.meter.microseconds.fetch_add(spent, Relaxed);
        self.meter.frames.fetch_add(frames.len() as u32, Relaxed);
        self.meter.rate.store(rate as u32, Relaxed);
        self.meter.blocks.fetch_add(1, Relaxed);
    }
}

impl StreetSound {
    pub fn start(bell: Vec3) -> Result<Self> {
        let (mut space, mixer) = Space::new(Limits::default());
        let meter = Arc::new(Meter::default());
        let ring = Bell {
            time: 0.0,
            tones: Default::default(),
            level: Decay::default(),
        };
        let place = Sound {
            position: bell,
            ..Sound::default()
        };
        space.stream(Box::new(ring), place);
        let wind = Wind {
            noise: Noise::new(7),
            body: Filter::default(),
            sway: Sine::default(),
        };
        let source = Measured {
            mixer: mixer.under(wind),
            meter: meter.clone(),
        };
        let floor = Aabb::new(vec3(-90.0, -0.5, -90.0), vec3(90.0, 0.0, 90.0));
        Ok(Self {
            _output: Output::start(source)?,
            space,
            ground: Boxes::new(vec![(floor, Material::STONE)]),
            meter,
            told: false,
        })
    }

    pub fn update(&mut self, eye: Vec3, turn: f32, delta: f32) -> Option<String> {
        self.space.listener.position = eye;
        self.space.listener.turn = Quat::from_rotation_y(-turn);
        self.space.update(delta, &self.ground);
        let blocks = self.meter.blocks.load(Relaxed);
        if self.told || blocks < PROOF {
            return None;
        }
        self.told = true;
        let frames = self.meter.frames.load(Relaxed) as f32;
        let rate = self.meter.rate.load(Relaxed);
        let seconds = frames / rate as f32;
        let load = self.meter.microseconds.load(Relaxed) as f32 / 10_000.0 / seconds;
        Some(format!(
            "sound {seconds:.2} s at {rate} Hz, {load:.2} % of one core, loudest {:.3}",
            self.meter.peak.load(Relaxed) as f32 / 1000.0
        ))
    }
}
