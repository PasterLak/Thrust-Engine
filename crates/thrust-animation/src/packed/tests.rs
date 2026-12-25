use super::*;
use crate::testing::person;
use thrust_asset::{Bind, Channel, Influence, Interpolation, Mesh, Track, Vertex};
use thrust_core::math::Affine3A;

fn body() -> (Skeleton, Shell) {
    let mut skeleton = person();
    let mut pose = Pose::rest(&skeleton);
    pose.place(&skeleton);
    skeleton.binds = (0..skeleton.joints.len())
        .map(|joint| Bind {
            joint,
            inverse: pose.world_of(joint).inverse(),
        })
        .collect();
    skeleton.morphs = vec![0.0; 2];
    let mut mesh = Mesh::default();
    let mut influences = Vec::new();
    for joint in 0..skeleton.joints.len() {
        for offset in [Vec3::splat(-0.07), Vec3::splat(0.07), Vec3::new(0.0, -0.2, 0.05)] {
            mesh.vertices.push(Vertex {
                position: (pose.at(joint) + offset).to_array(),
                normal: 0,
                uv: [0.0; 2],
            });
            influences.push(Influence {
                binds: [joint as u16, 0, 0, 0],
                weights: [u16::MAX, 0, 0, 0],
            });
        }
    }
    let mut shell = Shell::new(&skeleton);
    shell.add(&skeleton, &mesh, &influences);
    let moved = |length: f32| {
        vec![thrust_asset::MorphDelta {
            position: [length, 0.0, 0.0],
            normal: 0,
        }]
    };
    shell.add_morphs(0, &[moved(0.05), moved(0.2)]);
    (skeleton, shell)
}

fn walk(skeleton: &Skeleton, interpolation: Interpolation) -> Clip {
    let keys = 32;
    let times: Vec<f32> = (0..=keys).map(|key| key as f32 / keys as f32).collect();
    let mut tracks = Vec::new();
    for (joint, own) in skeleton.joints.iter().enumerate() {
        let swing = 0.1 + 0.07 * joint as f32;
        let turn = |time: &f32| {
            let angle = time * std::f32::consts::TAU + joint as f32;
            Quat::from_rotation_x(angle.sin() * swing) * Quat::from_rotation_z(angle.cos() * 0.1)
        };
        tracks.push(Track {
            joint,
            times: times.clone(),
            interpolation,
            channel: Channel::Rotation(times.iter().map(turn).collect()),
        });
        let place = |time: &f32| {
            let bounce = if joint == 0 {
                (time * 12.0).sin() * 0.03
            } else {
                0.0
            };
            own.rest.position + Vec3::Y * bounce
        };
        tracks.push(Track {
            joint,
            times: times.clone(),
            interpolation,
            channel: Channel::Position(times.iter().map(place).collect()),
        });
    }
    tracks.push(Track {
        joint: 0,
        times: times.clone(),
        interpolation,
        channel: Channel::Morphs {
            first: 0,
            count: 2,
            values: times
                .iter()
                .flat_map(|time| [*time, (time * 6.0).sin()])
                .collect(),
        },
    });
    Clip {
        name: "walk".to_owned(),
        duration: 1.0,
        tracks,
    }
}

fn raw_bytes(clip: &Clip) -> usize {
    let value = |track: &Track| match &track.channel {
        Channel::Rotation(values) => size_of_val(&values[..]),
        Channel::Position(values) | Channel::Scale(values) => size_of_val(&values[..]),
        Channel::Morphs { values, .. } => size_of_val(&values[..]),
    };
    let tracks = clip.tracks.iter();
    tracks
        .map(|track| size_of_val(&track.times[..]) + value(track) + size_of::<Track>())
        .sum()
}

#[test]
fn a_turn_survives_packing() {
    let mut random = thrust_core::Random::new(5);
    for _ in 0..2000 {
        let mut part = || random.unit() * 2.0 - 1.0;
        let turn = Quat::from_xyzw(part(), part(), part(), part()).normalize();
        let back = unpack_turn(&pack_turn(turn));
        assert!(turn.dot(back).abs() > 1.0 - 1e-6, "{turn} {back}");
        assert!((back.length() - 1.0).abs() < 1e-4);
    }
}

#[test]
fn the_error_at_the_skin_stays_below_the_limit() {
    let (skeleton, shell) = body();
    let clip = walk(&skeleton, Interpolation::Linear);
    let mut before = usize::MAX;
    for limit in [0.001, 0.005, 0.02] {
        let packed = PackedClip::new(&clip, &skeleton, &shell, limit).unwrap();
        let mut poses = [Pose::rest(&skeleton), Pose::rest(&skeleton)];
        for step in 0..1000 {
            let time = step as f32 / 999.0;
            let [exact, near] = &mut poses;
            exact.sample(&clip, time);
            near.sample(&packed, time);
            exact.place(&skeleton);
            near.place(&skeleton);
            for (joint, skin) in shell.boxes.iter().enumerate() {
                let gap = skin.gap(&exact.world_of(joint), &near.world_of(joint));
                assert!(gap <= limit * 1.02, "{gap} above {limit}");
            }
        }
        assert!(packed.error() <= limit && packed.error() > 0.0);
        assert!(packed.bytes() < before && packed.bytes() * 4 < raw_bytes(&clip));
        before = packed.bytes();
        println!(
            "limit {limit} m: error {:.5} m, {} bytes of {}",
            packed.error(),
            packed.bytes(),
            raw_bytes(&clip)
        );
    }
}

#[test]
fn a_still_track_keeps_one_value() {
    let (skeleton, shell) = body();
    let turn = Quat::from_rotation_y(0.7);
    let clip = Clip {
        name: String::new(),
        duration: 2.0,
        tracks: vec![Track {
            joint: 3,
            times: vec![0.0, 1.0, 2.0],
            interpolation: Interpolation::Linear,
            channel: Channel::Rotation(vec![turn; 3]),
        }],
    };
    let packed = PackedClip::new(&clip, &skeleton, &shell, 0.001).unwrap();
    assert_eq!((packed.tracks.len(), packed.words.len()), (1, 3));
    let mut pose = Pose::rest(&skeleton);
    pose.sample(&packed, 1.3);
    assert!(pose.joints[3].rotation.angle_between(turn) < 1e-3);
    assert_eq!(pose.joints[4], skeleton.joints[4].rest);
}

#[test]
fn a_jump_cannot_be_packed() {
    let (skeleton, shell) = body();
    let clip = walk(&skeleton, Interpolation::Step);
    let error = PackedClip::new(&clip, &skeleton, &shell, 1e-4).unwrap_err();
    assert!(error.to_string().contains("animation.pack"), "{error}");
}

#[test]
fn a_thinner_skeleton_takes_the_tracks_of_its_joints() {
    let (skeleton, shell) = body();
    let clip = walk(&skeleton, Interpolation::Linear);
    let joints: Vec<usize> = (0..8).collect();
    let thin = Skeleton {
        joints: skeleton.joints[..8].to_vec(),
        ..skeleton.clone()
    };
    let part = Shell {
        boxes: shell.boxes[..8].to_vec(),
        ..shell.clone()
    };
    let packed = PackedClip::for_joints(&clip, &thin, &joints, &part, 0.004).unwrap();
    assert!(packed.tracks.iter().all(|track| track.target < 8));
    assert!(PackedClip::for_joints(&clip, &thin, &joints, &shell, 0.004).is_err());
}

#[test]
#[ignore = "timing"]
fn cost_of_a_sample() {
    let (skeleton, shell) = body();
    let clip = walk(&skeleton, Interpolation::Linear);
    let packed = PackedClip::new(&clip, &skeleton, &shell, 0.002).unwrap();
    let mut pose = Pose::rest(&skeleton);
    let mut matrices = vec![Affine3A::IDENTITY; skeleton.binds.len()];
    let mut time = |clip: &dyn Fn(&mut Pose, f32)| {
        let start = std::time::Instant::now();
        for step in 0..200_000 {
            clip(&mut pose, (step % 997) as f32 / 997.0);
            std::hint::black_box(&pose);
        }
        start.elapsed().as_secs_f32() * 1e6 / 200_000.0
    };
    let raw = time(&|pose, at| pose.sample(&clip, at));
    let small = time(&|pose, at| pose.sample(&packed, at));
    println!(
        "{} joints: raw {raw:.3} us, {} bytes, packed {small:.3} us, {} bytes",
        skeleton.joints.len(),
        raw_bytes(&clip),
        packed.bytes()
    );
    pose.matrices(&skeleton, &mut matrices);
}
