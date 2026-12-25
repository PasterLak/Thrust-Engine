use crate::{Footage, Pose};
use thrust_asset::{Local, Skeleton};
use thrust_core::math::{Affine3A, Quat, Vec3};

#[derive(Clone, Copy, Debug, Default)]
pub struct Travel {
    pub offset: Vec3,
    pub yaw: f32,
}

impl Travel {
    pub fn then(self, next: Self) -> Self {
        Self {
            offset: self.offset + Quat::from_rotation_y(self.yaw) * next.offset,
            yaw: self.yaw + next.yaw,
        }
    }

    fn since(self, start: Self) -> Self {
        Self {
            offset: Quat::from_rotation_y(-start.yaw) * (self.offset - start.offset),
            yaw: wrapped(self.yaw - start.yaw),
        }
    }
}

fn wrapped(angle: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (angle + PI).rem_euclid(TAU) - PI
}

#[derive(Clone, Copy, Debug)]
pub struct Root {
    pub joint: usize,
    rest: Local,
    above: Affine3A,
    above_turn: Quat,
    place: Vec3,
    turn: Quat,
}

impl Root {
    pub fn new(skeleton: &Skeleton, joint: usize) -> Self {
        let mut pose = Pose::rest(skeleton);
        pose.place(skeleton);
        let parent = skeleton.joints[joint].parent;
        Self {
            joint,
            rest: skeleton.joints[joint].rest,
            above: parent.map_or(Affine3A::IDENTITY, |parent| pose.world_of(parent)),
            above_turn: pose.turn_above(skeleton, joint),
            place: pose.at(joint) * Vec3::new(1.0, 0.0, 1.0),
            turn: pose.turn(skeleton, joint),
        }
    }

    fn of(&self, local: &Local) -> Travel {
        let turned = self.above_turn * local.rotation * self.turn.inverse();
        let yaw = 2.0 * turned.y.atan2(turned.w);
        let place = self.above.transform_point3(local.position) * Vec3::new(1.0, 0.0, 1.0);
        Travel {
            offset: place - Quat::from_rotation_y(yaw) * self.place,
            yaw: wrapped(yaw),
        }
    }

    fn at(&self, clip: &impl Footage, time: f32) -> Travel {
        let mut local = self.rest;
        clip.joint(self.joint, time, &mut local);
        self.of(&local)
    }

    pub fn between(&self, clip: &impl Footage, from: f32, to: f32) -> Travel {
        if to >= from {
            return self.at(clip, to).since(self.at(clip, from));
        }
        let first = self.at(clip, clip.duration()).since(self.at(clip, from));
        first.then(self.at(clip, to).since(self.at(clip, 0.0)))
    }

    pub fn strip(&self, pose: &mut Pose) {
        let local = &mut pose.joints[self.joint];
        let travel = self.of(local);
        let back = Quat::from_rotation_y(-travel.yaw);
        let place = back * (self.above.transform_point3(local.position) - travel.offset);
        local.position = self.above.inverse().transform_point3(place);
        let turn = back * self.above_turn * local.rotation;
        local.rotation = (self.above_turn.inverse() * turn).normalize();
    }
}
