use crate::Pose;
use thrust_asset::Skeleton;
use thrust_core::math::{Quat, Vec3};

#[derive(Clone, Debug)]
pub struct Gaze {
    joints: Vec<(usize, f32)>,
    ahead: Vec3,
    pub widest: f32,
}

impl Gaze {
    pub fn new(skeleton: &Skeleton, joints: &[(usize, f32)], ahead: Vec3) -> Option<Self> {
        let (last, _) = joints.last()?;
        let mut left: f32 = joints.iter().map(|(_, share)| share).sum();
        let turn = Pose::rest(skeleton).turn(skeleton, *last);
        let mut shares = Vec::with_capacity(joints.len());
        for (joint, share) in joints {
            shares.push((*joint, if left > 0.0 { share / left } else { 1.0 }));
            left -= share;
        }
        shares.last_mut()?.1 = 1.0;
        Some(Self {
            joints: shares,
            ahead: turn.inverse() * ahead.normalize_or(Vec3::Z),
            widest: 1.4,
        })
    }
}

impl Pose {
    pub fn look(&mut self, skeleton: &Skeleton, gaze: &Gaze, target: Vec3, weight: f32) {
        self.place(skeleton);
        let last = gaze.joints[gaze.joints.len() - 1].0;
        let start = self.turn(skeleton, last) * gaze.ahead;
        for (joint, share) in &gaze.joints {
            let Some(wish) = (target - self.at(last)).try_normalize() else {
                return;
            };
            let arc = Quat::from_rotation_arc(start, wish).to_scaled_axis();
            let arc = arc.clamp_length_max(gaze.widest) * weight;
            let wish = Quat::from_scaled_axis(arc) * start;
            let ahead = self.turn(skeleton, last) * gaze.ahead;
            let step = Quat::IDENTITY.slerp(Quat::from_rotation_arc(ahead, wish), *share);
            let turn = self.turn(skeleton, *joint);
            self.set_turn(skeleton, *joint, step * turn);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::joint_named;
    use crate::testing::person;
    use thrust_core::math::vec3;

    fn angle(target: Vec3, weight: f32) -> (f32, f32) {
        let skeleton = person();
        let joint = |name| joint_named(&skeleton, name).unwrap();
        let shares = [(joint("spine"), 0.2), (joint("neck"), 0.3), (joint("head"), 0.5)];
        let gaze = Gaze::new(&skeleton, &shares, Vec3::Z).unwrap();
        let mut pose = Pose::rest(&skeleton);
        pose.look(&skeleton, &gaze, target, weight);
        let ahead = pose.turn(&skeleton, joint("head")) * Vec3::Z;
        let wish = (target - pose.at(joint("head"))).normalize();
        let spine = pose.turn(&skeleton, joint("spine")) * Vec3::Z;
        (ahead.angle_between(wish), spine.angle_between(Vec3::Z))
    }

    #[test]
    fn a_head_faces_its_target_and_the_spine_helps() {
        let (left, spine) = angle(vec3(2.0, 2.5, 2.0), 1.0);
        assert!(left < 2e-3, "{left}");
        assert!((0.05..0.35).contains(&spine), "{spine}");
    }

    #[test]
    fn a_head_never_turns_farther_than_allowed() {
        let (left, _) = angle(vec3(0.3, 1.7, -4.0), 1.0);
        assert!((1.5..1.8).contains(&left), "{left}");
        let (left, spine) = angle(vec3(0.0, 1.7, 4.0), 0.0);
        assert!(left < 1e-3 && spine < 1e-3);
    }
}
