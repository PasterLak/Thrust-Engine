use crate::{Goal, Limb, Pose};
use thrust_asset::{Channel, Clip, Interpolation, Joint, Local, Skeleton, Track};
use thrust_core::math::{Quat, Vec2, Vec3, vec3};

const KEYS: usize = 48;

pub struct Walk {
    pub velocity: Vec2,
    pub duration: f32,
    pub stance: f32,
    pub begin: f32,
    pub rooted: bool,
    pub turn: f32,
}

impl Walk {
    pub const STEADY: Self = Self {
        velocity: Vec2::ZERO,
        duration: 0.9,
        stance: 0.55,
        begin: 0.0,
        rooted: true,
        turn: 0.0,
    };
}

pub fn skeleton(joints: &[(&str, Option<usize>, Vec3)]) -> Skeleton {
    let joints = joints.iter().map(|(name, parent, position)| Joint {
        name: (*name).to_owned(),
        parent: *parent,
        rest: Local {
            position: *position,
            ..Local::IDENTITY
        },
    });
    Skeleton {
        joints: joints.collect(),
        ..Skeleton::default()
    }
}

pub fn person() -> Skeleton {
    skeleton(&[
        ("hips", None, Vec3::Y),
        ("thigh", Some(0), vec3(0.1, -0.1, 0.0)),
        ("knee", Some(1), vec3(0.0, -0.4, 0.0)),
        ("ankle", Some(2), vec3(0.0, -0.4, 0.0)),
        ("other_thigh", Some(0), vec3(-0.1, -0.1, 0.0)),
        ("other_knee", Some(4), vec3(0.0, -0.4, 0.0)),
        ("other_ankle", Some(5), vec3(0.0, -0.4, 0.0)),
        ("spine", Some(0), vec3(0.0, 0.3, 0.0)),
        ("neck", Some(7), vec3(0.0, 0.3, 0.0)),
        ("head", Some(8), vec3(0.0, 0.1, 0.0)),
        ("arm", Some(7), vec3(0.2, 0.2, 0.0)),
        ("elbow", Some(10), vec3(0.3, 0.0, 0.0)),
        ("hand", Some(11), vec3(0.3, 0.0, 0.0)),
    ])
}

pub fn rope(joints: usize, link: f32) -> Skeleton {
    let mut parts = vec![("", None, Vec3::ZERO)];
    parts.extend((1..joints).map(|index| ("", Some(index - 1), Vec3::Y * link)));
    skeleton(&parts)
}

pub fn walk(walk: &Walk) -> Clip {
    let skeleton = person();
    let legs = [3, 6].map(|foot| Limb::new(&skeleton, foot, Vec3::Z).unwrap());
    let reach = walk.velocity * walk.duration * walk.stance;
    let high = if walk.velocity == Vec2::ZERO { 0.0 } else { 0.15 };
    let mut gone = Vec3::ZERO;
    let poses: Vec<Pose> = (0..=KEYS)
        .map(|key| {
            let share = key as f32 / KEYS as f32;
            let mut pose = Pose::rest(&skeleton);
            pose.joints[0].position.y = 0.82;
            for (side, leg) in legs.iter().enumerate() {
                let phase = (share + walk.begin + side as f32 * 0.5).fract();
                let (along, lift) = if phase < walk.stance {
                    (0.5 - phase / walk.stance, 0.0)
                } else {
                    let part = (phase - walk.stance) / (1.0 - walk.stance);
                    (part - 0.5, (part * std::f32::consts::PI).sin() * high)
                };
                let place = reach * along;
                let across = if side == 0 { 0.1 } else { -0.1 };
                let goal = Goal::at(vec3(across + place.x, 0.1 + lift, place.y));
                pose.reach(&skeleton, leg, &goal);
            }
            if walk.rooted {
                let step = walk.duration / KEYS as f32;
                let yaw = walk.turn * share * walk.duration;
                pose.joints[0].position += gone;
                pose.joints[0].rotation = Quat::from_rotation_y(yaw);
                let middle = Quat::from_rotation_y(yaw + walk.turn * step * 0.5);
                gone += middle * vec3(walk.velocity.x, 0.0, walk.velocity.y) * step;
            }
            pose
        })
        .collect();
    let track = |joint, channel| Track {
        joint,
        times: (0..=KEYS)
            .map(|key| key as f32 / KEYS as f32 * walk.duration)
            .collect(),
        interpolation: Interpolation::Linear,
        channel,
    };
    let mut tracks: Vec<_> = (0..skeleton.joints.len())
        .map(|joint| {
            let turns = poses.iter().map(|pose| pose.joints[joint].rotation);
            track(joint, Channel::Rotation(turns.collect()))
        })
        .collect();
    let places = poses.iter().map(|pose| pose.joints[0].position).collect();
    tracks.push(track(0, Channel::Position(places)));
    Clip {
        name: String::new(),
        duration: walk.duration,
        tracks,
    }
}
