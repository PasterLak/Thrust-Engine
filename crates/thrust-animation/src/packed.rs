mod fit;
mod shell;

pub use shell::Shell;

use crate::{Footage, Pose};
use std::f32::consts::FRAC_1_SQRT_2;
use thrust_asset::{Clip, Local, Skeleton};
use thrust_core::math::{Quat, Vec3};
use thrust_core::{Error, Result};

const TURN_STEPS: f32 = 32767.0;
const STEPS: f32 = 65535.0;
const RANGE_WORDS: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Rotation,
    Position,
    Scale,
    Morph,
}

#[derive(Clone, Copy, Debug)]
struct PackedTrack {
    first: u32,
    keys: u16,
    target: u16,
    kind: Kind,
}

#[derive(Clone, Debug)]
pub struct PackedClip {
    pub name: String,
    duration: f32,
    error: f32,
    tracks: Box<[PackedTrack]>,
    words: Box<[u16]>,
}

#[derive(Default)]
struct Writer {
    tracks: Vec<PackedTrack>,
    words: Vec<u16>,
}

fn pack_turn(turn: Quat) -> [u16; 3] {
    let parts = turn.normalize().to_array();
    let mut largest = 0;
    for index in 1..4 {
        if parts[index].abs() > parts[largest].abs() {
            largest = index;
        }
    }
    let sign = if parts[largest] < 0.0 { -1.0 } else { 1.0 };
    let mut words = [0; 3];
    let others = (0..4).filter(|index| *index != largest);
    for (word, index) in words.iter_mut().zip(others) {
        let share = (parts[index] * sign * FRAC_1_SQRT_2 + 0.5).clamp(0.0, 1.0);
        *word = (share * TURN_STEPS).round() as u16;
    }
    words[0] |= (largest as u16 & 1) << 15;
    words[1] |= (largest as u16 >> 1) << 15;
    words
}

fn unpack_turn(words: &[u16]) -> Quat {
    let largest = usize::from(words[0] >> 15 | (words[1] >> 15) << 1);
    let part = |word: u16| (f32::from(word & 0x7fff) / TURN_STEPS - 0.5) * std::f32::consts::SQRT_2;
    let [a, b, c] = [part(words[0]), part(words[1]), part(words[2])];
    let rest = (1.0 - a * a - b * b - c * c).max(0.0).sqrt();
    let parts = match largest {
        0 => [rest, a, b, c],
        1 => [a, rest, b, c],
        2 => [a, b, rest, c],
        _ => [a, b, c, rest],
    };
    Quat::from_array(parts)
}

fn split(value: f32) -> [u16; 2] {
    let bits = value.to_bits();
    [bits as u16, (bits >> 16) as u16]
}

fn join(words: &[u16]) -> f32 {
    f32::from_bits(u32::from(words[0]) | u32::from(words[1]) << 16)
}

fn triple(words: &[u16]) -> Vec3 {
    Vec3::new(join(words), join(&words[2..]), join(&words[4..]))
}

impl Writer {
    fn track(&mut self, kind: Kind, target: usize, keys: usize) {
        self.tracks.push(PackedTrack {
            first: self.words.len() as u32,
            keys: keys as u16,
            target: target as u16,
            kind,
        });
    }

    fn turns(&mut self, joint: usize, values: &[Quat]) {
        self.track(Kind::Rotation, joint, values.len());
        self.words
            .extend(values.iter().flat_map(|value| pack_turn(*value)));
    }

    fn places(&mut self, kind: Kind, joint: usize, values: &[Vec3]) {
        self.track(kind, joint, values.len());
        let low = values.iter().copied().fold(Vec3::INFINITY, Vec3::min);
        let high = values.iter().copied().fold(Vec3::NEG_INFINITY, Vec3::max);
        self.words.extend(low.to_array().into_iter().flat_map(split));
        if values.len() == 1 {
            return;
        }
        let span = high - low;
        self.words.extend(span.to_array().into_iter().flat_map(split));
        for value in values {
            let share = (*value - low) / span.max(Vec3::splat(f32::MIN_POSITIVE));
            let steps = (share * STEPS).round().to_array();
            self.words.extend(steps.map(|step| step as u16));
        }
    }

    fn weights(&mut self, morph: usize, values: &[f32]) {
        self.track(Kind::Morph, morph, values.len());
        let low = values.iter().copied().fold(f32::INFINITY, f32::min);
        let high = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        self.words.extend(split(low));
        if values.len() == 1 {
            return;
        }
        let span = high - low;
        self.words.extend(split(span));
        let step = |value: &f32| ((value - low) / span.max(f32::MIN_POSITIVE) * STEPS).round() as u16;
        self.words.extend(values.iter().map(step));
    }
}

impl PackedTrack {
    fn spot(&self, share: f32) -> (usize, f32) {
        let last = usize::from(self.keys) - 1;
        let at = share * last as f32;
        let key = (at as usize).min(last.saturating_sub(1));
        (key, at - key as f32)
    }

    fn turn(&self, words: &[u16], share: f32) -> Quat {
        let words = &words[self.first as usize..];
        if self.keys == 1 {
            return unpack_turn(words);
        }
        let (key, part) = self.spot(share);
        let words = &words[key * 3..key * 3 + 6];
        unpack_turn(words).lerp(unpack_turn(&words[3..]), part)
    }

    fn place(&self, words: &[u16], share: f32) -> Vec3 {
        let words = &words[self.first as usize..];
        let low = triple(words);
        if self.keys == 1 {
            return low;
        }
        let span = triple(&words[6..]);
        let (key, part) = self.spot(share);
        let words = &words[RANGE_WORDS + key * 3..][..6];
        let step = |index: usize| f32::from(words[index]);
        let from = Vec3::new(step(0), step(1), step(2));
        let to = Vec3::new(step(3), step(4), step(5));
        low + span * (from.lerp(to, part) / STEPS)
    }

    fn weight(&self, words: &[u16], share: f32) -> f32 {
        let words = &words[self.first as usize..];
        let low = join(words);
        if self.keys == 1 {
            return low;
        }
        let (key, part) = self.spot(share);
        let [from, to] = [words[4 + key], words[5 + key]].map(f32::from);
        low + join(&words[2..]) * ((from + (to - from) * part) / STEPS)
    }

    fn write(&self, words: &[u16], share: f32, local: &mut Local) {
        match self.kind {
            Kind::Rotation => local.rotation = self.turn(words, share),
            Kind::Position => local.position = self.place(words, share),
            Kind::Scale => local.scale = self.place(words, share),
            Kind::Morph => {}
        }
    }
}

impl PackedClip {
    pub fn new(clip: &Clip, skeleton: &Skeleton, shell: &Shell, limit: f32) -> Result<Self> {
        let source: Vec<usize> = (0..skeleton.joints.len()).collect();
        Self::for_joints(clip, skeleton, &source, shell, limit)
    }

    pub fn for_joints(
        clip: &Clip,
        skeleton: &Skeleton,
        joints: &[usize],
        shell: &Shell,
        limit: f32,
    ) -> Result<Self> {
        let bad = |text: String| {
            Err(Error::new(
                "animation.pack",
                format!("clip {}: {text}", clip.name),
            ))
        };
        let fitting = joints.len() == skeleton.joints.len() && shell.boxes.len() == joints.len();
        if !fitting || !joints.is_sorted() {
            return bad("the joints do not fit the skeleton".to_owned());
        }
        let writer = fit::fit(clip, skeleton, joints, shell, limit);
        let mut packed = Self {
            name: clip.name.clone(),
            duration: clip.duration,
            error: 0.0,
            tracks: writer.tracks.into(),
            words: writer.words.into(),
        };
        packed.error = fit::greatest_error(clip, &packed, skeleton, joints, shell);
        if packed.error > limit {
            return bad(format!("{} m of error, more than {limit} m", packed.error));
        }
        Ok(packed)
    }

    pub fn error(&self) -> f32 {
        self.error
    }

    pub fn bytes(&self) -> usize {
        size_of_val(&*self.tracks) + size_of_val(&*self.words)
    }

    fn share(&self, time: f32) -> f32 {
        if self.duration > 0.0 {
            (time / self.duration).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

impl Footage for PackedClip {
    fn duration(&self) -> f32 {
        self.duration
    }

    fn show(&self, pose: &mut Pose, time: f32) {
        let share = self.share(time);
        for track in &self.tracks {
            let target = usize::from(track.target);
            if track.kind == Kind::Morph {
                pose.morphs[target] = track.weight(&self.words, share);
            } else {
                track.write(&self.words, share, &mut pose.joints[target]);
            }
        }
    }

    fn joint(&self, joint: usize, time: f32, local: &mut Local) {
        let share = self.share(time);
        let own = |track: &&PackedTrack| usize::from(track.target) == joint;
        for track in self.tracks.iter().filter(own) {
            track.write(&self.words, share, local);
        }
    }
}

#[cfg(test)]
mod tests;
