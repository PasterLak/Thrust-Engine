use std::f32::consts::{PI, TAU};
use thrust_animation::{Goal, Limb, Pose, joint_named};
use thrust_asset::{Channel, Clip, Interpolation, Skeleton, Track};
use thrust_core::math::{Quat, Vec3, vec3};
use thrust_core::{Error, Result};

use crate::mannequin::SOLE;

const KEYS: usize = 32;
const TOE: f32 = 0.13;

#[derive(Clone, Copy)]
pub struct Gait {
    pub speed: f32,
    pub duration: f32,
    pub stance: f32,
    ahead: f32,
    lift: f32,
    low: f32,
    bounce: f32,
    lean: f32,
    arm: f32,
    elbow: f32,
    push: f32,
}

pub const WALK: Gait = Gait {
    speed: 1.4,
    duration: 0.96,
    stance: 0.6,
    ahead: -0.02,
    lift: 0.05,
    low: 0.035,
    bounce: 0.016,
    lean: 0.04,
    arm: 0.38,
    elbow: 0.3,
    push: 0.55,
};

pub const RUN: Gait = Gait {
    speed: 4.2,
    duration: 0.64,
    stance: 0.3,
    ahead: -0.1,
    lift: 0.24,
    low: 0.065,
    bounce: -0.03,
    lean: 0.2,
    arm: 0.75,
    elbow: 1.5,
    push: 0.9,
};

pub struct Body {
    pub legs: [Limb; 2],
    pub hips: usize,
    pub spine: usize,
    pub chest: usize,
    pub neck: usize,
    pub head: usize,
    arms: [usize; 2],
    fores: [usize; 2],
}

fn smooth(share: f32) -> f32 {
    let share = share.clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

impl Body {
    pub fn of(skeleton: &Skeleton) -> Result<Self> {
        let find = |name: &str| {
            joint_named(skeleton, name).ok_or_else(|| Error::new("character.joint", name.to_owned()))
        };
        let leg = |name: &str| {
            let end = find(name)?;
            Limb::new(skeleton, end, Vec3::Z).ok_or_else(|| Error::new("character.leg", name.to_owned()))
        };
        Ok(Self {
            legs: [leg("foot_l")?, leg("foot_r")?],
            hips: find("hips")?,
            spine: find("spine")?,
            chest: find("chest")?,
            neck: find("neck")?,
            head: find("head")?,
            arms: [find("arm_l")?, find("arm_r")?],
            fores: [find("fore_l")?, find("fore_r")?],
        })
    }

    fn hang(&self, pose: &mut Pose, side: usize, swing: f32, out: f32, elbow: f32) {
        let sign = if side == 0 { 1.0 } else { -1.0 };
        pose.joints[self.arms[side]].rotation =
            Quat::from_rotation_x(-swing) * Quat::from_rotation_z(sign * out);
        pose.joints[self.fores[side]].rotation = Quat::from_rotation_x(-elbow);
    }

    fn foot(&self, skeleton: &Skeleton, pose: &mut Pose, side: usize, place: Vec3, pitch: f32) {
        let sign = if side == 0 { 1.0 } else { -1.0 };
        let goal = Goal {
            turn: Some(Quat::from_rotation_y(sign * 0.12) * Quat::from_rotation_x(pitch)),
            ..Goal::at(vec3(sign * 0.095 + place.x, place.y, place.z - 0.02))
        };
        pose.reach(skeleton, &self.legs[side], &goal);
    }

    pub fn stride(&self, skeleton: &Skeleton, gait: &Gait) -> Clip {
        self.record(skeleton, gait.duration, |pose, share| {
            let turn = share * TAU;
            let high = (2.0 * (turn - PI * gait.stance)).cos();
            pose.joints[self.hips].position.y += gait.bounce * high - gait.low;
            let yaw = turn.cos() * 0.12;
            pose.joints[self.hips].rotation = Quat::from_rotation_y(-yaw);
            pose.joints[self.spine].rotation =
                Quat::from_rotation_y(yaw * 0.9) * Quat::from_rotation_x(gait.lean * 0.6);
            pose.joints[self.chest].rotation =
                Quat::from_rotation_y(yaw * 1.1) * Quat::from_rotation_x(gait.lean * 0.4);
            pose.joints[self.neck].rotation =
                Quat::from_rotation_y(-yaw) * Quat::from_rotation_x(-gait.lean * 0.8);
            let length = gait.speed * gait.duration * gait.stance;
            for side in 0..2 {
                let phase = (share + side as f32 * 0.5).fract();
                let (ahead, lift, pitch) = if phase < gait.stance {
                    let part = phase / gait.stance;
                    let strike = -0.26 * (1.0 - smooth(part / 0.2));
                    let push = gait.push * smooth((part - 0.55) / 0.45);
                    (length * (0.5 - part), push.sin() * TOE, strike + push)
                } else {
                    let part = (phase - gait.stance) / (1.0 - gait.stance);
                    let ease = smooth(part);
                    let kick = (part * PI).sin();
                    let pitch = gait.push + (-0.26 - gait.push) * ease + kick * gait.lift * 2.0;
                    let toe = gait.push.sin() * TOE * (1.0 - ease);
                    (length * (ease - 0.5), toe + gait.lift * kick, pitch)
                };
                self.foot(
                    skeleton,
                    pose,
                    side,
                    vec3(0.0, SOLE + lift, ahead + gait.ahead),
                    pitch,
                );
                let swing = -(turn + side as f32 * PI).cos();
                let bend = gait.elbow * (1.0 + 0.25 * swing);
                self.hang(pose, side, swing * gait.arm, 0.02, bend);
            }
        })
    }

    pub fn idle(&self, skeleton: &Skeleton) -> Clip {
        self.record(skeleton, 3.6, |pose, share| {
            let breath = (share * TAU).sin();
            pose.joints[self.hips].position += vec3((share * TAU).cos() * 0.006, breath * 0.002 - 0.012, 0.0);
            pose.joints[self.chest].rotation = Quat::from_rotation_x(breath * -0.018);
            pose.joints[self.neck].rotation = Quat::from_rotation_x(breath * 0.012);
            for side in 0..2 {
                let ahead = if side == 0 { 0.03 } else { -0.03 };
                self.foot(skeleton, pose, side, vec3(0.0, SOLE, ahead), 0.0);
                self.hang(pose, side, 0.03, 0.03 + breath * 0.012, 0.22);
            }
        })
    }

    pub fn crouch(&self, skeleton: &Skeleton) -> Clip {
        self.record(skeleton, 1.0, |pose, share| {
            let breath = (share * TAU).sin() * 0.004;
            pose.joints[self.hips].position += vec3(0.0, breath - 0.48, -0.12);
            pose.joints[self.hips].rotation = Quat::from_rotation_x(0.35);
            pose.joints[self.spine].rotation = Quat::from_rotation_x(0.45);
            pose.joints[self.chest].rotation = Quat::from_rotation_x(0.25);
            pose.joints[self.neck].rotation = Quat::from_rotation_x(-0.6);
            self.foot(skeleton, pose, 0, vec3(0.03, SOLE, 0.1), 0.0);
            self.foot(skeleton, pose, 1, vec3(-0.02, SOLE + 0.07, -0.16), 0.6);
            for side in 0..2 {
                self.hang(pose, side, 1.0, 0.12, 0.5);
            }
        })
    }

    pub fn airborne(&self, skeleton: &Skeleton, rising: bool) -> Clip {
        self.record(skeleton, 1.0, |pose, share| {
            let sway = (share * TAU).sin() * 0.04;
            let (knees, arms, out, lean) = if rising {
                ([(0.3, 0.12, 0.35), (0.02, -0.26, 0.9)], [0.9, -0.5], 0.25, 0.12)
            } else {
                ([(0.22, 0.14, 0.1), (0.12, -0.12, 0.35)], [0.35, 0.1], 0.75, 0.06)
            };
            pose.joints[self.spine].rotation = Quat::from_rotation_x(lean);
            for (side, (lift, ahead, pitch)) in knees.into_iter().enumerate() {
                self.foot(skeleton, pose, side, vec3(0.0, SOLE + lift, ahead + sway), pitch);
                self.hang(pose, side, arms[side] + sway * 2.0, out, 0.7);
            }
        })
    }

    fn record(&self, skeleton: &Skeleton, duration: f32, shape: impl Fn(&mut Pose, f32)) -> Clip {
        let keys: Vec<_> = (0..=KEYS)
            .map(|key| {
                let mut pose = Pose::rest(skeleton);
                shape(&mut pose, key as f32 / KEYS as f32);
                pose
            })
            .collect();
        let times: Vec<_> = (0..=KEYS)
            .map(|key| key as f32 / KEYS as f32 * duration)
            .collect();
        let track = |joint, channel| Track {
            joint,
            times: times.clone(),
            interpolation: Interpolation::Linear,
            channel,
        };
        let mut tracks: Vec<_> = (0..skeleton.joints.len())
            .map(|joint| {
                let turns = keys.iter().map(|pose| pose.joints[joint].rotation).collect();
                track(joint, Channel::Rotation(turns))
            })
            .collect();
        let places = keys.iter().map(|pose| pose.joints[self.hips].position).collect();
        tracks.push(track(self.hips, Channel::Position(places)));
        Clip {
            name: String::new(),
            duration,
            tracks,
        }
    }
}
