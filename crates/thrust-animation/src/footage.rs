use crate::Pose;
use crate::pose::Spot;
use thrust_asset::{Channel, Clip, Local, Track};

pub trait Footage {
    fn duration(&self) -> f32;
    fn show(&self, pose: &mut Pose, time: f32);
    fn joint(&self, joint: usize, time: f32, local: &mut Local);
}

pub(crate) fn place(track: &Track, time: f32, local: &mut Local) {
    let spot = Spot::find(track, time);
    match &track.channel {
        Channel::Position(values) => local.position = spot.mix(|key| values[key]),
        Channel::Scale(values) => local.scale = spot.mix(|key| values[key]),
        Channel::Rotation(values) => local.rotation = spot.turn(values),
        Channel::Morphs { .. } => {}
    }
}

impl Footage for Clip {
    fn duration(&self) -> f32 {
        self.duration
    }

    fn show(&self, pose: &mut Pose, time: f32) {
        for track in &self.tracks {
            if let Channel::Morphs { first, count, values } = &track.channel {
                let spot = Spot::find(track, time);
                for (target, weight) in pose.morphs[*first..first + count].iter_mut().enumerate() {
                    *weight = spot.mix(|key| values[key * count + target]);
                }
            } else {
                place(track, time, &mut pose.joints[track.joint]);
            }
        }
    }

    fn joint(&self, joint: usize, time: f32, local: &mut Local) {
        for track in self.tracks.iter().filter(|track| track.joint == joint) {
            place(track, time, local);
        }
    }
}
