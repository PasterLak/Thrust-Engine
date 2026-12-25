#![allow(dead_code)]

use std::f32::consts::TAU;
use std::sync::Arc;
use thrust_audio::{
    Boxes, Clip, Frame, Limits, Material, Mixer, Noise, Sound, Source, Space, Stream, save_wav,
};
use thrust_core::math::Vec3;
use thrust_spatial::Aabb;

pub const RATE: f32 = 48000.0;
pub const FRAME: usize = 800;
pub const SECONDS: f32 = FRAME as f32 / RATE;

pub struct Tone {
    pub frequency: f32,
    pub phase: f32,
}

pub struct Hiss(pub Noise);

pub struct Knock(pub bool);

impl Stream for Tone {
    fn fill(&mut self, samples: &mut [f32], rate: f32) -> bool {
        for sample in samples {
            self.phase = (self.phase + self.frequency / rate).fract();
            *sample = (self.phase * TAU).sin() * 0.25;
        }
        true
    }
}

impl Stream for Hiss {
    fn fill(&mut self, samples: &mut [f32], _: f32) -> bool {
        samples.fill_with(|| self.0.sample() * 0.25);
        true
    }
}

impl Stream for Knock {
    fn fill(&mut self, samples: &mut [f32], _: f32) -> bool {
        samples.fill(0.0);
        if !std::mem::replace(&mut self.0, true) {
            samples[0] = 0.5;
        }
        true
    }
}

pub fn tone(frequency: f32) -> Box<Tone> {
    Box::new(Tone {
        frequency,
        phase: 0.0,
    })
}

pub fn hiss() -> Box<Hiss> {
    Box::new(Hiss(Noise::new(7)))
}

pub fn clip(name: &str, frames: &[Frame]) -> Arc<Clip> {
    let file = format!("thrust-{name}-{}.wav", std::process::id());
    let path = std::env::temp_dir().join(file);
    save_wav(&path, frames, RATE as u32).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    Arc::new(Clip::from_wav(&bytes).unwrap())
}

pub fn space() -> (Space, Mixer) {
    Space::new(Limits::default())
}

pub fn at(x: f32, y: f32, z: f32) -> Sound {
    Sound {
        position: Vec3::new(x, y, z),
        ..Sound::default()
    }
}

pub fn wall(min: [f32; 3], max: [f32; 3], material: Material) -> (Aabb, Material) {
    (Aabb::new(min.into(), max.into()), material)
}

pub fn hall(size: Vec3, material: Material) -> Boxes {
    let half = size * 0.5;
    let boxes = (0..6).map(|side| {
        let axis = side / 2;
        let sign = if side % 2 == 0 { 1.0 } else { -1.0 };
        let (mut center, mut reach) = (Vec3::ZERO, half + 0.2);
        center[axis] = sign * (half[axis] + 0.1);
        reach[axis] = 0.1;
        (Aabb::around(center, reach), material)
    });
    Boxes::new(boxes.collect())
}

pub fn level(frames: &[Frame], side: usize) -> f32 {
    (frames.iter().map(|frame| frame[side].powi(2)).sum::<f32>() / frames.len() as f32).sqrt()
}

pub fn decibels(ratio: f32) -> f32 {
    20.0 * ratio.log10()
}

pub fn run(
    space: &mut Space,
    mixer: &mut Mixer,
    walls: &impl thrust_audio::Walls,
    frames: usize,
    mut step: impl FnMut(&mut Space, f32),
) -> Vec<Frame> {
    let mut all = vec![[0.0; 2]; frames * FRAME];
    for (index, part) in all.chunks_mut(FRAME).enumerate() {
        step(space, index as f32 * SECONDS);
        space.update(SECONDS, walls);
        mixer.fill(part, RATE);
    }
    all
}

pub fn steepest(frames: &[Frame]) -> f32 {
    let jumps = frames
        .windows(3)
        .flat_map(|three| [0, 1].map(|side| (three[0][side] - 2.0 * three[1][side] + three[2][side]).abs()));
    jumps.fold(0.0, f32::max)
}
