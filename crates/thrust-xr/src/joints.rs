use crate::{Hand, Side};
use thrust_core::Pose;
use thrust_core::math::{Mat3, Quat, Vec3, vec3};

pub const JOINTS: usize = 26;

const PALM: usize = 0;
const THUMB_TIP: usize = 5;
const INDEX_KNUCKLE: usize = 7;
const INDEX_TIP: usize = 10;
const MIDDLE_TIP: usize = 15;
const FINGERS: [[usize; 2]; 3] = [[12, 15], [17, 20], [22, 25]];
const TOUCHING: f32 = 0.012;
const APART: f32 = 0.035;
const FIST: f32 = 0.5;
const TO_FACE: f32 = 0.7;
const SHOULDER: Vec3 = vec3(0.17, -0.2, 0.02);
const GRASP: f32 = 0.028;

pub type Joints = [Pose; JOINTS];

fn pinch(joints: &Joints, tip: usize) -> f32 {
    let gap = joints[THUMB_TIP].position.distance(joints[tip].position);
    ((APART - gap) / (APART - TOUCHING)).clamp(0.0, 1.0)
}

fn fist(joints: &Joints) -> f32 {
    let ahead = joints[PALM].forward();
    let curl = |[knuckle, tip]: [usize; 2]| {
        let finger = (joints[tip].position - joints[knuckle].position).normalize_or(ahead);
        ((0.6 - finger.dot(ahead)) / 1.2).clamp(0.0, 1.0)
    };
    FINGERS.map(curl).iter().sum::<f32>() / FINGERS.len() as f32
}

pub fn grip_of_palm(side: Side, palm: Pose) -> Pose {
    let hand = sign(side);
    let turn = Mat3::from_cols(Vec3::Y * hand, Vec3::Z, Vec3::X * hand);
    Pose {
        position: palm.position - palm.up() * GRASP,
        rotation: palm.rotation * Quat::from_mat3(&turn),
    }
}

pub fn palm_of_grip(side: Side, grip: Pose) -> Pose {
    let hand = sign(side);
    let turn = Mat3::from_cols(Vec3::Y * hand, Vec3::Z, Vec3::X * hand);
    let rotation = grip.rotation * Quat::from_mat3(&turn).inverse();
    Pose {
        position: grip.position + rotation * Vec3::Y * GRASP,
        rotation,
    }
}

fn sign(side: Side) -> f32 {
    match side {
        Side::Left => -1.0,
        Side::Right => 1.0,
    }
}

pub(crate) fn bare_hand(joints: Joints, side: Side, head: Pose) -> Hand {
    let palm = joints[PALM];
    let squeeze = fist(&joints);
    let ahead = head.forward();
    let yaw = Quat::from_rotation_y((-ahead.x).atan2(-ahead.z));
    let shoulder = head.position + yaw * (SHOULDER * vec3(sign(side), 1.0, 1.0));
    let knuckle = joints[INDEX_KNUCKLE].position;
    let mut hand = Hand {
        grip: Some(grip_of_palm(side, palm)),
        aim: Some(Pose::looking(knuckle, knuckle * 2.0 - shoulder)),
        trigger: pinch(&joints, INDEX_TIP),
        squeeze,
        joints: Some(joints),
        bare: true,
        ..Hand::default()
    };
    let to_face = (head.position - palm.position).normalize_or(Vec3::Y);
    if side == Side::Left && palm.up().dot(to_face) < -TO_FACE {
        hand.menu = hand.trigger > FIST;
        hand.trigger = 0.0;
    } else if hand.trigger < FIST && squeeze < FIST {
        hand.stick[1] = pinch(&joints, MIDDLE_TIP);
    }
    hand
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    const HEAD: Pose = Pose {
        position: vec3(0.0, 1.6, 0.0),
        rotation: Quat::IDENTITY,
    };

    fn open(rotation: Quat) -> Joints {
        let place = vec3(0.2, 1.2, -0.4);
        std::array::from_fn(|index| {
            let (across, ahead) = match index {
                0 | 1 => (0.0, 0.0),
                2..=5 => (-0.06, 0.01 * index as f32 - 0.02),
                _ => {
                    let finger = (index - 6) / 5;
                    let along = (index - 6) % 5;
                    (finger as f32 * 0.022 - 0.03, along as f32 * 0.03)
                }
            };
            Pose {
                position: place + rotation * vec3(across, 0.0, -ahead),
                rotation,
            }
        })
    }

    #[test]
    fn an_open_hand_presses_nothing_and_points_away_from_the_shoulder() {
        let hand = bare_hand(open(Quat::IDENTITY), Side::Right, HEAD);
        assert!(hand.bare && !hand.menu);
        assert_eq!([hand.trigger, hand.stick[1]], [0.0; 2]);
        assert!(hand.squeeze < 0.05, "{}", hand.squeeze);
        assert!(hand.aim.unwrap().forward().z < -0.8);
    }

    #[test]
    fn touching_fingers_press() {
        let mut joints = open(Quat::IDENTITY);
        joints[THUMB_TIP].position = joints[INDEX_TIP].position;
        let hand = bare_hand(joints, Side::Right, HEAD);
        assert_eq!([hand.trigger, hand.stick[1]], [1.0, 0.0]);
        joints[THUMB_TIP].position = joints[MIDDLE_TIP].position + Vec3::X * 0.01;
        let hand = bare_hand(joints, Side::Right, HEAD);
        assert!(hand.trigger < 0.3 && hand.stick[1] == 1.0);
    }

    #[test]
    fn a_fist_squeezes() {
        let mut joints = open(Quat::IDENTITY);
        for [knuckle, tip] in FINGERS {
            joints[tip].position = joints[knuckle].position + vec3(0.0, -0.02, 0.03);
        }
        assert!(bare_hand(joints, Side::Right, HEAD).squeeze > 0.9);
    }

    #[test]
    fn a_pinch_before_the_face_asks_for_the_menu() {
        let mut joints = open(Quat::from_rotation_y(PI) * Quat::from_rotation_x(PI * 0.75));
        joints[THUMB_TIP].position = joints[INDEX_TIP].position;
        let hand = bare_hand(joints, Side::Left, HEAD);
        assert!(hand.menu && hand.trigger == 0.0);
        assert!(!bare_hand(joints, Side::Right, HEAD).menu);
    }

    #[test]
    fn grip_and_palm_belong_together() {
        let palm = Pose {
            position: vec3(0.1, 1.0, -0.3),
            rotation: Quat::from_rotation_y(0.7) * Quat::from_rotation_x(0.4),
        };
        for side in [Side::Left, Side::Right] {
            let back = palm_of_grip(side, grip_of_palm(side, palm));
            assert!(back.position.distance(palm.position) < 1e-5);
            assert!(back.rotation.dot(palm.rotation).abs() > 0.9999);
        }
        let grip = grip_of_palm(Side::Right, palm);
        assert!(grip.forward().dot(-palm.right()) > 0.999);
    }
}
