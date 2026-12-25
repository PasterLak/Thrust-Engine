use super::shell::Skin;
use super::{Kind, PackedClip, PackedTrack, Shell, Writer};
use crate::pose::Spot;
use crate::{Footage, Pose};
use thrust_asset::{Channel, Clip, Local, Skeleton, Track};
use thrust_core::math::{Affine3A, Quat, Vec3};

const RATE: f32 = 120.0;
const MOST_KEYS: usize = u16::MAX as usize;
const MORPH_SHARE: f32 = 0.2;
const CLEAR: f32 = 0.98;

struct Moments {
    times: Vec<f32>,
    locals: Vec<Local>,
    skins: Vec<Skin>,
    joints: usize,
}

struct Chain<'a> {
    clip: &'a Clip,
    moments: &'a Moments,
    above: Vec<[Affine3A; 2]>,
}

fn times(clip: &Clip) -> Vec<f32> {
    let steps = (clip.duration * RATE).ceil().max(1.0) as usize;
    let mut times: Vec<f32> = (0..=steps)
        .map(|step| clip.duration * step as f32 / steps as f32)
        .collect();
    let keys = clip.tracks.iter().flat_map(|track| &track.times);
    times.extend(keys.filter(|time| (0.0..=clip.duration).contains(*time)));
    times.sort_unstable_by(f32::total_cmp);
    times.dedup();
    times
}

fn counts(clip: &Clip, track: &Track) -> Vec<usize> {
    let most = ((clip.duration * RATE).ceil() as usize + 1).clamp(2, MOST_KEYS);
    let mut counts: Vec<usize> = (1..=8).collect();
    while let Some(last) = counts.last().copied().filter(|last| *last < most) {
        counts.push((last * 5).div_ceil(4));
    }
    counts.push(track.times.len());
    counts.push(most);
    counts.retain(|count| *count <= most);
    counts.sort_unstable();
    counts.dedup();
    counts
}

fn turns(clip: &Clip, track: &Track, count: usize) -> Vec<Quat> {
    let sample = |time| {
        let mut local = Local::IDENTITY;
        crate::footage::place(track, time, &mut local);
        local.rotation
    };
    spread(clip.duration, count).map(sample).collect()
}

fn vectors(clip: &Clip, track: &Track, count: usize) -> Vec<Vec3> {
    let sample = |time| {
        let mut local = Local::IDENTITY;
        crate::footage::place(track, time, &mut local);
        match track.channel {
            Channel::Scale(_) => local.scale,
            _ => local.position,
        }
    };
    spread(clip.duration, count).map(sample).collect()
}

fn spread(duration: f32, count: usize) -> impl Iterator<Item = f32> {
    let steps = (count - 1).max(1) as f32;
    (0..count).map(move |key| duration * key as f32 / steps)
}

impl Moments {
    fn new(clip: &Clip, skeleton: &Skeleton, joints: &[usize], shell: &Shell) -> Self {
        let times = times(clip);
        let count = joints.len();
        let mut locals = Vec::with_capacity(times.len() * count);
        for time in &times {
            for (joint, source) in skeleton.joints.iter().zip(joints) {
                let mut local = joint.rest;
                clip.joint(*source, *time, &mut local);
                locals.push(local);
            }
        }
        let mut skins = vec![Skin::NONE; locals.len()];
        for (locals, skins) in locals.chunks(count).zip(skins.chunks_mut(count)) {
            for joint in (0..count).rev() {
                skins[joint].include(&shell.boxes[joint], &Affine3A::IDENTITY);
                if let Some(parent) = skeleton.joints[joint].parent {
                    let own = skins[joint];
                    skins[parent].include(&own, &locals[joint].matrix());
                }
            }
        }
        Self {
            times,
            locals,
            skins,
            joints: count,
        }
    }
}

impl Chain<'_> {
    fn error(&self, joint: usize, writer: &Writer, limit: f32) -> f32 {
        let mut error = 0.0f32;
        for (moment, time) in self.moments.times.iter().enumerate() {
            let index = moment * self.moments.joints + joint;
            let raw = &self.moments.locals[index];
            let mut local = *raw;
            for track in &writer.tracks {
                track.write(&writer.words, time / self.clip.duration.max(1e-6), &mut local);
            }
            let [exact, packed] = self.above[moment];
            let skin = &self.moments.skins[index];
            error = error.max(skin.gap(&(exact * raw.matrix()), &(packed * local.matrix())));
            if error > limit {
                break;
            }
        }
        error
    }

    fn pack(&self, joint: usize, source: usize, limit: f32) -> Writer {
        let mut writer = Writer::default();
        let own = |track: &&Track| track.joint == source && !matches!(track.channel, Channel::Morphs { .. });
        let tracks: Vec<_> = self.clip.tracks.iter().filter(own).collect();
        for (number, track) in tracks.iter().enumerate() {
            let start = (writer.tracks.len(), writer.words.len());
            let limit = limit * (0.7 + 0.3 * (number + 1) as f32 / tracks.len() as f32);
            for count in counts(self.clip, track) {
                writer.tracks.truncate(start.0);
                writer.words.truncate(start.1);
                match track.channel {
                    Channel::Rotation(_) => writer.turns(joint, &turns(self.clip, track, count)),
                    Channel::Scale(_) => {
                        writer.places(Kind::Scale, joint, &vectors(self.clip, track, count));
                    }
                    _ => writer.places(Kind::Position, joint, &vectors(self.clip, track, count)),
                }
                if self.error(joint, &writer, limit) <= limit {
                    break;
                }
            }
        }
        writer
    }
}

fn morphs(clip: &Clip, shell: &Shell, limit: f32, writer: &mut Writer) {
    let moments = times(clip);
    for track in &clip.tracks {
        let Channel::Morphs { first, count, values } = &track.channel else {
            continue;
        };
        for target in 0..*count {
            let exact = |time: f32| Spot::find(track, time).mix(|key| values[key * count + target]);
            let reach = shell.morphs[first + target].max(1e-6);
            let start = (writer.tracks.len(), writer.words.len());
            for keys in counts(clip, track) {
                writer.tracks.truncate(start.0);
                writer.words.truncate(start.1);
                let weights: Vec<f32> = spread(clip.duration, keys).map(exact).collect();
                writer.weights(first + target, &weights);
                let track = writer.tracks[start.0];
                let near = |time: &f32| {
                    let share = time / clip.duration.max(1e-6);
                    (track.weight(&writer.words, share) - exact(*time)).abs() * reach <= limit
                };
                if moments.iter().all(near) {
                    break;
                }
            }
        }
    }
}

pub(super) fn fit(clip: &Clip, skeleton: &Skeleton, joints: &[usize], shell: &Shell, limit: f32) -> Writer {
    let morphing = |track: &&Track| matches!(track.channel, Channel::Morphs { .. });
    let part = if clip.tracks.iter().any(|track| morphing(&track)) {
        MORPH_SHARE
    } else {
        0.0
    };
    let moments = Moments::new(clip, skeleton, joints, shell);
    let count = joints.len();
    let mut depths = vec![1usize; count];
    let mut deepest = vec![1usize; count];
    for joint in 0..count {
        if let Some(parent) = skeleton.joints[joint].parent {
            depths[joint] = depths[parent] + 1;
        }
    }
    for joint in (0..count).rev() {
        deepest[joint] = deepest[joint].max(depths[joint]);
        if let Some(parent) = skeleton.joints[joint].parent {
            deepest[parent] = deepest[parent].max(deepest[joint]);
        }
    }
    let still = [Affine3A::IDENTITY; 2];
    let mut places = vec![vec![still; moments.times.len()]; count];
    let mut output = Writer::default();
    for joint in 0..count {
        let above = match skeleton.joints[joint].parent {
            Some(parent) => places[parent].clone(),
            None => vec![still; moments.times.len()],
        };
        let chain = Chain {
            clip,
            moments: &moments,
            above,
        };
        let limit = limit * (1.0 - part) * CLEAR * depths[joint] as f32 / deepest[joint] as f32;
        let packed = chain.pack(joint, joints[joint], limit);
        for (moment, time) in moments.times.iter().enumerate() {
            let raw = moments.locals[moment * count + joint];
            let mut local = raw;
            for track in &packed.tracks {
                track.write(&packed.words, time / clip.duration.max(1e-6), &mut local);
            }
            let [exact, near] = chain.above[moment];
            places[joint][moment] = [exact * raw.matrix(), near * local.matrix()];
        }
        let start = output.words.len() as u32;
        output.words.extend(packed.words);
        output
            .tracks
            .extend(packed.tracks.into_iter().map(|track| PackedTrack {
                first: track.first + start,
                ..track
            }));
    }
    let targets = shell.morphs.len().max(1) as f32;
    morphs(clip, shell, limit * part * CLEAR / targets, &mut output);
    output
}

pub(super) fn greatest_error(
    clip: &Clip,
    packed: &PackedClip,
    skeleton: &Skeleton,
    joints: &[usize],
    shell: &Shell,
) -> f32 {
    let mut poses = [Pose::rest(skeleton), Pose::rest(skeleton)];
    let morphs = clip.tracks.iter().filter_map(|track| match &track.channel {
        Channel::Morphs { first, count, values } => Some((track, *first, *count, values)),
        _ => None,
    });
    let morphs: Vec<_> = morphs.collect();
    let mut error = 0.0f32;
    for time in times(clip) {
        let [exact, near] = &mut poses;
        for (local, source) in exact.joints.iter_mut().zip(joints) {
            clip.joint(*source, time, local);
        }
        packed.show(near, time);
        for (track, first, count, values) in &morphs {
            let spot = Spot::find(track, time);
            for target in 0..*count {
                exact.morphs[first + target] = spot.mix(|key| values[key * count + target]);
            }
        }
        exact.place(skeleton);
        near.place(skeleton);
        let bent = (0..joints.len())
            .map(|joint| shell.boxes[joint].gap(&exact.world_of(joint), &near.world_of(joint)))
            .fold(0.0, f32::max);
        let weights = exact.morphs.iter().zip(&near.morphs).zip(&shell.morphs);
        let morphed: f32 = weights.map(|((a, b), reach)| (a - b).abs() * reach).sum();
        error = error.max(bent + morphed);
    }
    error
}
