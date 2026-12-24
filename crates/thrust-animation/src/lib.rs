use std::ops::{Add, Mul};
use thrust_asset::{Channel, Clip, Interpolation, Local, Skeleton, Track};
use thrust_core::math::{Affine3A, Quat, Vec4};

#[derive(Clone, Debug)]
pub struct Pose {
    pub joints: Vec<Local>,
    pub morphs: Vec<f32>,
    world: Vec<Affine3A>,
}

impl Pose {
    pub fn rest(skeleton: &Skeleton) -> Self {
        Self {
            joints: skeleton.joints.iter().map(|joint| joint.rest).collect(),
            morphs: skeleton.morphs.clone(),
            world: vec![Affine3A::IDENTITY; skeleton.joints.len()],
        }
    }

    pub fn reset(&mut self, skeleton: &Skeleton) {
        for (local, joint) in self.joints.iter_mut().zip(&skeleton.joints) {
            *local = joint.rest;
        }
        self.morphs.copy_from_slice(&skeleton.morphs);
    }

    pub fn sample(&mut self, clip: &Clip, time: f32) {
        for track in &clip.tracks {
            self.apply(track, time);
        }
    }

    pub fn sample_looped(&mut self, clip: &Clip, time: f32) {
        let time = if clip.duration > 0.0 {
            time.rem_euclid(clip.duration)
        } else {
            0.0
        };
        self.sample(clip, time);
    }

    pub fn blend(&mut self, other: &Self, amount: f32) {
        for (own, other) in self.joints.iter_mut().zip(&other.joints) {
            own.position = own.position.lerp(other.position, amount);
            own.rotation = own.rotation.slerp(other.rotation, amount);
            own.scale = own.scale.lerp(other.scale, amount);
        }
        for (own, other) in self.morphs.iter_mut().zip(&other.morphs) {
            *own += (other - *own) * amount;
        }
    }

    pub fn matrices(&mut self, skeleton: &Skeleton, output: &mut [Affine3A]) {
        for (index, joint) in skeleton.joints.iter().enumerate() {
            let local = self.joints[index].matrix();
            self.world[index] = match joint.parent {
                Some(parent) => self.world[parent] * local,
                None => local,
            };
        }
        for (matrix, bind) in output.iter_mut().zip(&skeleton.binds) {
            *matrix = self.world[bind.joint] * bind.inverse;
        }
    }

    pub fn joint(&self, joint: usize) -> Option<&Affine3A> {
        self.world.get(joint)
    }

    fn apply(&mut self, track: &Track, time: f32) {
        let spot = Spot::find(track, time);
        match &track.channel {
            Channel::Position(values) => self.joints[track.joint].position = spot.mix(|key| values[key]),
            Channel::Scale(values) => self.joints[track.joint].scale = spot.mix(|key| values[key]),
            Channel::Rotation(values) => self.joints[track.joint].rotation = spot.turn(values),
            Channel::Morphs { first, count, values } => {
                for (target, weight) in self.morphs[*first..first + count].iter_mut().enumerate() {
                    *weight = spot.mix(|key| values[key * count + target]);
                }
            }
        }
    }
}

struct Spot {
    keys: [usize; 2],
    part: f32,
    span: f32,
    interpolation: Interpolation,
}

impl Spot {
    fn find(track: &Track, time: f32) -> Self {
        let next = track.times.partition_point(|key| *key <= time);
        let last = track.times.len() - 1;
        let keys = [next.saturating_sub(1), next.min(last)];
        let span = track.times[keys[1]] - track.times[keys[0]];
        let part = if span > 0.0 {
            ((time - track.times[keys[0]]) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        Self {
            keys,
            part,
            span,
            interpolation: track.interpolation,
        }
    }

    fn mix<T: Copy + Add<Output = T> + Mul<f32, Output = T>>(&self, value: impl Fn(usize) -> T) -> T {
        let ([from, to], t) = (self.keys, self.part);
        match self.interpolation {
            Interpolation::Step => value(from),
            Interpolation::Linear => value(from) * (1.0 - t) + value(to) * t,
            Interpolation::Cubic => {
                let (square, cube) = (t * t, t * t * t);
                value(from * 3 + 1) * (2.0 * cube - 3.0 * square + 1.0)
                    + value(from * 3 + 2) * (self.span * (cube - 2.0 * square + t))
                    + value(to * 3 + 1) * (3.0 * square - 2.0 * cube)
                    + value(to * 3) * (self.span * (cube - square))
            }
        }
    }

    fn turn(&self, values: &[Quat]) -> Quat {
        if self.interpolation == Interpolation::Linear {
            return values[self.keys[0]].slerp(values[self.keys[1]], self.part);
        }
        Quat::from_vec4(self.mix(|key| Vec4::from(values[key]))).normalize()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;
    use thrust_asset::{Bind, Joint};
    use thrust_core::math::Vec3;

    fn arm() -> Skeleton {
        let joint = |parent, height: f32| Joint {
            name: String::new(),
            parent,
            rest: Local {
                position: Vec3::Y * height,
                ..Local::IDENTITY
            },
        };
        Skeleton {
            joints: vec![joint(None, 0.0), joint(Some(0), 1.0)],
            binds: vec![Bind {
                joint: 1,
                inverse: Affine3A::from_translation(-Vec3::Y),
            }],
            morphs: vec![0.0; 2],
        }
    }

    fn track(channel: Channel, interpolation: Interpolation) -> Clip {
        Clip {
            name: String::new(),
            duration: 2.0,
            tracks: vec![Track {
                joint: 1,
                times: vec![0.0, 2.0],
                interpolation,
                channel,
            }],
        }
    }

    #[test]
    fn the_rest_pose_leaves_vertices_alone() {
        let skeleton = arm();
        let mut matrices = [Affine3A::ZERO];
        Pose::rest(&skeleton).matrices(&skeleton, &mut matrices);
        assert!(matrices[0].abs_diff_eq(Affine3A::IDENTITY, 1e-6));
    }

    #[test]
    fn a_turned_joint_moves_what_hangs_on_it() {
        let skeleton = arm();
        let clip = track(
            Channel::Rotation(vec![Quat::IDENTITY, Quat::from_rotation_z(FRAC_PI_2)]),
            Interpolation::Linear,
        );
        let mut pose = Pose::rest(&skeleton);
        pose.sample(&clip, 9.0);
        let mut matrices = [Affine3A::ZERO];
        pose.matrices(&skeleton, &mut matrices);
        let tip = matrices[0].transform_point3(Vec3::Y * 2.0);
        assert!(tip.abs_diff_eq(Vec3::new(-1.0, 1.0, 0.0), 1e-5), "{tip}");
        assert_eq!(pose.joint(1).map(|joint| joint.translation.y), Some(1.0));
    }

    #[test]
    fn keys_interpolate_step_linear_and_cubic() {
        let skeleton = arm();
        let ends = |interpolation, values: Vec<Vec3>, time| {
            let mut pose = Pose::rest(&skeleton);
            pose.sample(&track(Channel::Position(values), interpolation), time);
            pose.joints[1].position.x
        };
        let line = || vec![Vec3::ZERO, Vec3::X * 4.0];
        assert_eq!(ends(Interpolation::Step, line(), 1.5), 0.0);
        assert_eq!(ends(Interpolation::Linear, line(), 1.5), 3.0);
        assert_eq!(ends(Interpolation::Linear, line(), -1.0), 0.0);
        let flat = vec![
            Vec3::ZERO,
            Vec3::ZERO,
            Vec3::ZERO,
            Vec3::ZERO,
            Vec3::X * 4.0,
            Vec3::ZERO,
        ];
        assert_eq!(ends(Interpolation::Cubic, flat.clone(), 1.0), 2.0);
        assert_eq!(ends(Interpolation::Cubic, flat, 2.0), 4.0);
    }

    #[test]
    fn morph_weights_loop_and_blend() {
        let skeleton = arm();
        let channel = Channel::Morphs {
            first: 0,
            count: 2,
            values: vec![0.0, 1.0, 1.0, 0.0],
        };
        let mut pose = Pose::rest(&skeleton);
        pose.sample_looped(&track(channel, Interpolation::Linear), 2.5);
        assert_eq!(pose.morphs, [0.25, 0.75]);
        pose.blend(&Pose::rest(&skeleton), 0.5);
        assert_eq!(pose.morphs, [0.125, 0.375]);
    }
}
