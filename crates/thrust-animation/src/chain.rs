use crate::Pose;
use std::f32::consts::PI;
use thrust_asset::Skeleton;
use thrust_core::math::{Quat, Vec3};

const ROUNDS: usize = 48;
const CLOSE: f32 = 1e-3;
const LARGEST: f32 = 0.5;
const NUDGE: f32 = 0.05;

#[derive(Clone, Copy, Debug)]
pub struct Limit {
    pub swing: f32,
    pub twist: f32,
}

impl Limit {
    pub const FREE: Self = Self { swing: PI, twist: PI };

    fn keep(self, turn: Quat, axis: Vec3) -> Quat {
        let turn = if turn.w < 0.0 { -turn } else { turn };
        let along = axis * turn.xyz().dot(axis);
        let twist = Quat::from_xyzw(along.x, along.y, along.z, turn.w);
        let twist = if twist.length_squared() > 1e-10 {
            twist.normalize()
        } else {
            Quat::IDENTITY
        };
        let swing = turn * twist.inverse();
        let held = |turn: Quat, most: f32| {
            let turned = turn.to_scaled_axis();
            Quat::from_scaled_axis(turned.clamp_length_max(most))
        };
        held(swing, self.swing) * held(twist, self.twist)
    }
}

#[derive(Clone, Debug)]
pub struct Chain {
    joints: Vec<usize>,
    pub limits: Vec<Limit>,
}

impl Chain {
    pub fn new(skeleton: &Skeleton, root: usize, tip: usize) -> Option<Self> {
        let mut joints = vec![tip];
        let mut joint = tip;
        while joint != root {
            joint = skeleton.joints.get(joint)?.parent?;
            joints.push(joint);
        }
        joints.reverse();
        (joints.len() > 1).then(|| Self {
            limits: vec![Limit::FREE; joints.len() - 1],
            joints,
        })
    }

    pub fn joints(&self) -> &[usize] {
        &self.joints
    }
}

impl Pose {
    pub fn curl(&mut self, skeleton: &Skeleton, chain: &Chain, goal: Vec3, weight: f32) -> f32 {
        self.place(skeleton);
        let tip = chain.joints[chain.joints.len() - 1];
        let goal = self.at(tip).lerp(goal, weight.clamp(0.0, 1.0));
        let mut left = self.at(tip).distance(goal);
        for _ in 0..ROUNDS {
            if left < CLOSE {
                break;
            }
            let mut end = self.at(tip);
            for (index, limit) in chain.limits.iter().enumerate().rev() {
                let joint = chain.joints[index];
                let place = self.at(joint);
                let (Some(from), Some(to)) = ((end - place).try_normalize(), (goal - place).try_normalize())
                else {
                    continue;
                };
                let arc = Quat::from_rotation_arc(from, to).to_scaled_axis();
                let arc = Quat::from_scaled_axis(arc.clamp_length_max(LARGEST));
                end = place + self.swing(skeleton, chain, (index, *limit), arc) * (end - place);
            }
            self.place_from(skeleton, chain.joints[0]);
            let now = self.at(tip).distance(goal);
            if left - now < CLOSE * 0.1 && now > CLOSE {
                let along = (goal - self.at(chain.joints[0])).normalize_or(Vec3::Y);
                let nudge = Quat::from_axis_angle(along.any_orthonormal_vector(), NUDGE);
                for (index, limit) in chain.limits.iter().enumerate().skip(1).rev() {
                    self.swing(skeleton, chain, (index, *limit), nudge);
                }
                self.place_from(skeleton, chain.joints[0]);
            }
            left = now;
        }
        self.at(tip).distance(goal)
    }

    fn swing(
        &mut self,
        skeleton: &Skeleton,
        chain: &Chain,
        (index, limit): (usize, Limit),
        by: Quat,
    ) -> Quat {
        let joint = chain.joints[index];
        let above = self.turn_above(skeleton, joint);
        let old = self.joints[joint].rotation;
        let rest = skeleton.joints[joint].rest.rotation;
        let axis = skeleton.joints[chain.joints[index + 1]].rest.position;
        let local = above.inverse() * by * above * old;
        let kept = limit.keep(rest.inverse() * local, axis.normalize_or(Vec3::Y));
        self.joints[joint].rotation = (rest * kept).normalize();
        above * self.joints[joint].rotation * old.inverse() * above.inverse()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::rope;
    use thrust_core::math::vec3;

    #[test]
    fn a_long_chain_reaches_its_goal() {
        let skeleton = rope(12, 0.1);
        let chain = Chain::new(&skeleton, 0, 11).unwrap();
        for goal in [
            vec3(0.6, 0.4, 0.2),
            vec3(-0.3, 0.2, 0.7),
            vec3(0.0, 0.6, 0.0),
            vec3(0.5, -0.5, 0.0),
        ] {
            let mut pose = Pose::rest(&skeleton);
            let left = pose.curl(&skeleton, &chain, goal, 1.0);
            assert!(left < 0.01, "{goal} {left}");
            for pair in chain.joints().windows(2) {
                assert!((pose.at(pair[0]).distance(pose.at(pair[1])) - 0.1).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn joints_keep_their_limits() {
        let skeleton = rope(12, 0.1);
        let mut chain = Chain::new(&skeleton, 0, 11).unwrap();
        chain.limits.fill(Limit {
            swing: 0.3,
            twist: 0.0,
        });
        let mut pose = Pose::rest(&skeleton);
        let left = pose.curl(&skeleton, &chain, vec3(0.6, 0.6, 0.0), 1.0);
        assert!(left < 0.02, "{left}");
        pose.curl(&skeleton, &chain, vec3(0.0, -1.0, 0.1), 1.0);
        for joint in &pose.joints {
            let turned = joint.rotation.to_scaled_axis();
            assert!(turned.length() < 0.301 && turned.y.abs() < 0.03, "{turned}");
        }
    }
}
