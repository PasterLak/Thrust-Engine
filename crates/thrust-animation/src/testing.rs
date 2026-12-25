use thrust_asset::{Joint, Local, Skeleton};
use thrust_core::math::{Vec3, vec3};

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
