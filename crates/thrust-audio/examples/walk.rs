use std::f32::consts::{PI, TAU};
use std::path::PathBuf;
use thrust_audio::{
    Boxes, Decay, Filter, Frame, Limits, Material, Noise, Opening, Sine, Sound, Source, Space, Stream,
    save_wav,
};
use thrust_core::math::{Quat, Vec3};
use thrust_core::{Error, Result};
use thrust_spatial::Aabb;

const RATE: u32 = 48000;
const FRAMES_PER_SECOND: u32 = 90;
const LENGTH: f32 = 60.0;
const EAR: f32 = 1.7;
const HIGH: f32 = 2.6;
const DOOR: f32 = 2.1;
const YARD_DOOR: Vec3 = Vec3::new(10.1, 1.2, 2.5);
const OPENS: f32 = 33.0;
const THUNDER: f32 = 46.0;
const MELODY: [f32; 8] = [392.0, 440.0, 523.3, 587.3, 523.3, 440.0, 392.0, 329.6];
const WALK: [(f32, f32, f32, f32); 13] = [
    (0.0, 3.0, 3.0, 0.0),
    (6.0, 3.0, 3.0, 360.0),
    (10.0, 3.0, 1.2, 360.0),
    (13.0, 3.0, -2.5, 360.0),
    (18.0, 6.0, -5.0, 300.0),
    (22.0, 3.0, -2.5, 180.0),
    (25.0, 3.0, 1.5, 180.0),
    (29.0, 6.1, 2.5, 270.0),
    (32.0, 8.5, 2.5, 270.0),
    (36.0, 9.0, 2.5, 270.0),
    (40.0, 13.0, 2.5, 270.0),
    (50.0, 16.0, 2.5, 270.0),
    (60.0, 16.0, 2.5, 90.0),
];

struct Fire {
    noise: Noise,
    body: Filter,
    snap: Decay,
}

struct Clock {
    time: f32,
    noise: Noise,
    ring: Filter,
    tick: Decay,
}

struct Radio {
    time: f32,
    tones: [Sine; 3],
    note: usize,
    level: Decay,
}

struct Drip {
    wait: f32,
    noise: Noise,
    tone: Sine,
    pitch: f32,
    level: Decay,
}

struct Bird {
    time: f32,
    tone: Sine,
}

struct Thunder {
    noise: Noise,
    body: Filter,
    crack: Decay,
    roll: Decay,
    begun: bool,
}

impl Stream for Fire {
    fn fill(&mut self, samples: &mut [f32], rate: f32) -> bool {
        self.body.tune(400.0, 0.7, rate);
        for sample in samples {
            if self.noise.unit() < 9.0 / rate {
                self.snap.strike(self.noise.range(0.2, 0.8));
            }
            let hiss = self.noise.sample();
            *sample = self.body.low(hiss) * 0.12 + hiss * self.snap.sample(0.002, rate) * 0.5;
        }
        true
    }
}

impl Stream for Clock {
    fn fill(&mut self, samples: &mut [f32], rate: f32) -> bool {
        self.ring.tune(2600.0, 9.0, rate);
        for sample in samples {
            self.time += 1.0 / rate;
            if self.time > 0.5 {
                self.time -= 0.5;
                self.tick.strike(1.0);
            }
            *sample = self
                .ring
                .band(self.noise.sample() * self.tick.sample(0.004, rate));
        }
        true
    }
}

impl Stream for Radio {
    fn fill(&mut self, samples: &mut [f32], rate: f32) -> bool {
        for sample in samples {
            self.time += 1.0 / rate;
            if self.time > 0.36 {
                self.time = 0.0;
                self.note = (self.note + 1) % MELODY.len();
                self.level.strike(0.35);
            }
            let level = self.level.sample(0.3, rate) * (self.time * 200.0).min(1.0);
            let base = MELODY[self.note];
            let [a, b, c] = &mut self.tones;
            let sum = a.sample(base, rate) + b.sample(base * 2.0, rate) * 0.5;
            *sample = (sum + c.sample(base * 5.0, rate) * 0.2) * level;
        }
        true
    }
}

impl Stream for Drip {
    fn fill(&mut self, samples: &mut [f32], rate: f32) -> bool {
        for sample in samples {
            self.wait -= 1.0 / rate;
            if self.wait < 0.0 {
                self.wait = self.noise.range(0.6, 1.5);
                self.pitch = self.noise.range(900.0, 1500.0);
                self.level.strike(0.6);
            }
            self.pitch += self.pitch * 6.0 / rate;
            let tone = self.tone.sample(self.pitch.min(6000.0), rate);
            *sample = tone * self.level.sample(0.018, rate);
        }
        true
    }
}

impl Stream for Bird {
    fn fill(&mut self, samples: &mut [f32], rate: f32) -> bool {
        for sample in samples {
            self.time = (self.time + 1.0 / rate) % 2.4;
            let chirp = (self.time * 7.0).fract();
            let shape = if self.time < 0.86 {
                (chirp * PI).sin().powi(2)
            } else {
                0.0
            };
            *sample = self.tone.sample(3200.0 + 1400.0 * (chirp * TAU).sin(), rate) * shape * 0.4;
        }
        true
    }
}

impl Stream for Thunder {
    fn fill(&mut self, samples: &mut [f32], rate: f32) -> bool {
        self.body.tune(160.0, 0.6, rate);
        if !std::mem::replace(&mut self.begun, true) {
            self.crack.strike(1.0);
            self.roll.strike(1.0);
        }
        for sample in samples {
            let noise = self.noise.sample();
            let crack = noise * self.crack.sample(0.12, rate) * 0.5;
            *sample = crack + self.body.low(noise) * self.roll.sample(1.6, rate) * 2.5;
        }
        !self.roll.silent()
    }
}

fn block(from: [f32; 3], to: [f32; 3], material: Material) -> (Aabb, Material) {
    (Aabb::new(from.into(), to.into()), material)
}

fn house(yard_open: bool) -> Boxes {
    use Material as M;
    let mut boxes = vec![
        block([-90.0, -0.5, -90.0], [90.0, -0.01, 90.0], M::GRASS),
        block([0.0, -0.01, 0.0], [10.0, 0.0, 5.0], M::WOOD),
        block([0.0, -0.01, -9.0], [10.0, 0.0, 0.0], M::STONE),
        block([-0.2, HIGH, -0.2], [10.2, HIGH + 0.2, 5.2], M::PLASTER),
        block([-0.2, 5.0, -9.2], [10.2, 5.2, 0.0], M::STONE),
        block([-0.2, 0.0, 5.0], [10.2, HIGH, 5.2], M::BRICK),
        block([-0.2, 0.0, -0.2], [0.0, HIGH, 5.0], M::BRICK),
        block([-0.2, 0.0, -9.2], [0.0, 5.0, -0.2], M::STONE),
        block([10.0, 0.0, -9.2], [10.2, 5.0, -0.2], M::STONE),
        block([0.0, 0.0, -9.2], [10.0, 5.0, -9.0], M::STONE),
        block([0.0, 0.0, -0.2], [2.5, 5.0, 0.0], M::STONE),
        block([3.5, 0.0, -0.2], [10.0, 5.0, 0.0], M::STONE),
        block([2.5, DOOR, -0.2], [3.5, 5.0, 0.0], M::STONE),
        block([6.0, 0.0, 0.0], [6.2, HIGH, 2.0], M::PLASTER),
        block([6.0, 0.0, 3.0], [6.2, HIGH, 5.0], M::PLASTER),
        block([6.0, DOOR, 2.0], [6.2, HIGH, 3.0], M::PLASTER),
        block([10.0, 0.0, 0.0], [10.2, HIGH, 2.0], M::BRICK),
        block([10.0, 0.0, 3.0], [10.2, HIGH, 5.0], M::BRICK),
        block([10.0, DOOR, 2.0], [10.2, HIGH, 3.0], M::BRICK),
        block([0.5, 0.0, 4.2], [3.5, 0.9, 4.9], M::CLOTH),
    ];
    if !yard_open {
        boxes.push(block([10.05, 0.0, 2.0], [10.15, DOOR, 3.0], M::WOOD));
    }
    Boxes::new(boxes)
}

fn stand(time: f32) -> (Vec3, Quat) {
    let next = WALK
        .iter()
        .position(|key| key.0 > time)
        .unwrap_or(WALK.len() - 1)
        .max(1);
    let (from, to) = (WALK[next - 1], WALK[next]);
    let share = ((time - from.0) / (to.0 - from.0)).clamp(0.0, 1.0);
    let share = share * share * (3.0 - 2.0 * share);
    let mix = |a: f32, b: f32| a + (b - a) * share;
    let position = Vec3::new(mix(from.1, to.1), EAR, mix(from.2, to.2));
    (position, Quat::from_rotation_y(mix(from.3, to.3).to_radians()))
}

fn sound(x: f32, y: f32, z: f32, loudness: f32) -> Sound {
    Sound {
        position: Vec3::new(x, y, z),
        loudness,
        ..Sound::default()
    }
}

fn main() -> Result<()> {
    let path = std::env::args()
        .nth(1)
        .map_or_else(|| PathBuf::from(".cache/walk.wav"), PathBuf::from);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(Error::wrap("walk.folder", folder.display()))?;
    }
    let (mut space, mut mixer) = Space::new(Limits::default());
    space.volume = 1.3;
    let sources: [(Box<dyn Stream>, Sound); 5] = [
        (
            Box::new(Fire {
                noise: Noise::new(1),
                body: Filter::default(),
                snap: Decay::default(),
            }),
            sound(0.6, 0.5, 2.0, 1.2),
        ),
        (
            Box::new(Clock {
                time: 0.0,
                noise: Noise::new(2),
                ring: Filter::default(),
                tick: Decay::default(),
            }),
            sound(5.7, 1.9, 4.0, 0.9),
        ),
        (
            Box::new(Radio {
                time: 0.0,
                tones: Default::default(),
                note: 0,
                level: Decay::default(),
            }),
            sound(9.3, 1.0, 0.6, 0.9),
        ),
        (
            Box::new(Drip {
                wait: 0.5,
                noise: Noise::new(3),
                tone: Sine::default(),
                pitch: 1000.0,
                level: Decay::default(),
            }),
            sound(8.0, 0.1, -7.0, 0.9),
        ),
        (
            Box::new(Bird {
                time: 0.0,
                tone: Sine::default(),
            }),
            sound(17.0, 4.0, 7.0, 2.0),
        ),
    ];
    for (stream, sound) in sources {
        space.stream(stream, sound);
    }
    let walls = [house(false), house(true)];
    let size = (RATE / FRAMES_PER_SECOND) as usize;
    let mut frames = vec![Frame::default(); (LENGTH * RATE as f32) as usize];
    let mut struck = false;
    for (index, part) in frames.chunks_mut(size).enumerate() {
        let time = (index * size) as f32 / RATE as f32;
        let (position, turn) = stand(time);
        (space.listener.position, space.listener.turn) = (position, turn);
        let opened = ((time - OPENS) / 0.8).clamp(0.0, 1.0);
        space.set_openings(&[
            Opening {
                position: Vec3::new(3.0, 1.2, -0.1),
                open: 1.0,
            },
            Opening {
                position: Vec3::new(6.1, 1.2, 2.5),
                open: 1.0,
            },
            Opening {
                position: YARD_DOOR,
                open: opened,
            },
        ]);
        if time > THUNDER && !std::mem::replace(&mut struck, true) {
            let thunder = Thunder {
                noise: Noise::new(4),
                body: Filter::default(),
                crack: Decay::default(),
                roll: Decay::default(),
                begun: false,
            };
            let far = Sound {
                near: 400.0,
                reach: 20_000.0,
                travels: true,
                ..sound(700.0, 500.0, -500.0, 1.2)
            };
            space.stream(Box::new(thunder), far);
        }
        space.update(size as f32 / RATE as f32, &walls[usize::from(opened > 0.0)]);
        mixer.fill(part, RATE as f32);
        if (index as u32).is_multiple_of(FRAMES_PER_SECOND * 3) {
            let power = |side: usize| part.iter().map(|frame| frame[side].powi(2)).sum::<f32>();
            let [left, right] = [0, 1].map(|side| 10.0 * (power(side) / size as f32).log10());
            let room = space.room();
            println!(
                "{time:>5.1} s  {left:>6.1} {right:>6.1} dB  decay {:.2} s  wet {:.2}",
                room.decay[0], room.wet
            );
        }
    }
    let loudest = frames
        .iter()
        .flatten()
        .fold(0.0f32, |most, sample| most.max(sample.abs()));
    save_wav(&path, &frames, RATE)?;
    println!("{} peak {loudest:.2}", path.display());
    Ok(())
}
