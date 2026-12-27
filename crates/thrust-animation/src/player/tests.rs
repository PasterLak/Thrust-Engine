use super::*;
use crate::testing::person;
use std::f32::consts::{FRAC_PI_2, TAU};
use thrust_asset::{Channel, Clip, Interpolation, Track};
use thrust_core::math::{vec2, vec3};

const FRAME: f32 = 1.0 / 60.0;

fn clip(duration: f32, joint: usize, keys: usize, value: impl Fn(f32) -> (Vec3, Quat)) -> Clip {
    let times: Vec<_> = (0..=keys)
        .map(|key| key as f32 / keys as f32 * duration)
        .collect();
    let part = |channel| Track {
        joint,
        times: times.clone(),
        interpolation: Interpolation::Linear,
        channel,
    };
    let values = || times.iter().map(|time| value(time / duration));
    Clip {
        name: String::new(),
        duration,
        tracks: vec![
            part(Channel::Position(values().map(|value| value.0).collect())),
            part(Channel::Rotation(values().map(|value| value.1).collect())),
        ],
    }
}

fn walk(speed: f32, duration: f32) -> Clip {
    clip(duration, 0, 8, |share| {
        let bob = (share * TAU).sin() * 0.02;
        (vec3(0.0, 1.0 + bob, speed * duration * share), Quat::IDENTITY)
    })
}

fn swing(angle: f32) -> Clip {
    clip(1.0, 10, 32, |share| {
        let turn = angle * (share * TAU).sin();
        (vec3(0.2, 0.2, 0.0), Quat::from_rotation_z(angle + turn))
    })
}

fn state(motion: Motion) -> State {
    State {
        motion,
        speed: 1.0,
        looped: true,
    }
}

fn travelled(player: &mut Player, clips: &[Clip], frames: usize) -> (Vec3, f32) {
    let skeleton = person();
    let mut pose = Pose::rest(&skeleton);
    let (mut place, mut yaw) = (Vec3::ZERO, 0.0);
    for _ in 0..frames {
        let step = player.advance(&skeleton, clips, FRAME, &mut pose, |_| {});
        place += Quat::from_rotation_y(yaw) * step.offset;
        yaw += step.yaw;
        let hips = pose.joints[0].position;
        assert!(hips.x.abs() < 1e-5 && hips.z.abs() < 1e-5, "{hips}");
    }
    (place, yaw)
}

#[test]
fn a_walk_moves_the_actor_and_not_the_pose() {
    let clips = [walk(1.5, 1.0), walk(4.5, 0.6)];
    let line = Motion::Line(vec![(1.5, 0), (4.5, 1)]);
    let mut player = Player::new(&person(), vec![state(line)], Vec::new(), Some(0));
    player.aim(vec2(1.5, 0.0));
    let (place, _) = travelled(&mut player, &clips, 150);
    assert!((place.z - 1.5 * 2.5).abs() < 0.01, "{place}");
    player.aim(vec2(9.0, 0.0));
    let (place, _) = travelled(&mut player, &clips, 120);
    assert!((place.z - 9.0).abs() < 0.01, "{place}");
}

#[test]
fn a_turning_walk_goes_round() {
    let clips = [clip(1.0, 0, 90, |share| {
        let turn = Quat::from_rotation_y(share * FRAC_PI_2);
        (Vec3::Y + turn * vec3(-2.0, 0.0, 0.0) + Vec3::X * 2.0, turn)
    })];
    let mut player = Player::new(&person(), vec![state(Motion::Clip(0))], Vec::new(), Some(0));
    let (place, yaw) = travelled(&mut player, &clips, 120);
    assert!((yaw - FRAC_PI_2 * 2.0).abs() < 1e-3, "{yaw}");
    assert!((place - vec3(4.0, 0.0, 0.0)).length() < 0.02, "{place}");
}

#[test]
fn a_change_of_state_makes_no_jump() {
    let skeleton = person();
    let clips = [swing(0.5), swing(-0.9)];
    let states = vec![state(Motion::Clip(0)), state(Motion::Clip(1))];
    let mut player = Player::new(&skeleton, states, Vec::new(), None);
    let mut pose = Pose::rest(&skeleton);
    let (mut last, mut fastest) = (None::<f32>, 0.0f32);
    for frame in 0..200 {
        if frame == 40 || frame == 48 {
            player.go(1 - player.state(), 0.3);
        }
        player.advance(&skeleton, &clips, FRAME, &mut pose, |_| {});
        let angle = pose.joints[10].rotation.to_scaled_axis().z;
        fastest = fastest.max(last.map_or(0.0, |last| (angle - last).abs()));
        last = Some(angle);
    }
    let mut lone = Pose::rest(&skeleton);
    lone.sample(&clips[player.state()], player.phase());
    let same = lone.joints[10].rotation.dot(pose.joints[10].rotation).abs();
    assert!(same > 1.0 - 1e-6, "{same}");
    assert!(fastest < 0.2, "{fastest}");
}

#[test]
fn cues_are_heard_once_a_loop() {
    let skeleton = person();
    let clips = [walk(1.0, 0.5)];
    let cues = [(0.0, 7), (0.3, 8)].map(|(time, name)| Cue { clip: 0, time, name });
    let mut player = Player::new(&skeleton, vec![state(Motion::Clip(0))], cues.to_vec(), None);
    let mut pose = Pose::rest(&skeleton);
    let mut heard = [0; 2];
    for _ in 0..119 {
        player.advance(&skeleton, &clips, FRAME, &mut pose, |name| {
            heard[(name - 7) as usize] += 1;
        });
    }
    assert_eq!(heard, [4, 4]);
}

#[test]
fn a_cue_at_the_end_of_a_single_motion_is_heard_once() {
    let skeleton = person();
    let clips = [walk(1.0, 1.0)];
    let cues = vec![Cue {
        clip: 0,
        time: 1.0,
        name: 7,
    }];
    let single = State {
        looped: false,
        ..state(Motion::Clip(0))
    };
    for delta in [0.25, 0.3, FRAME] {
        let mut player = Player::new(&skeleton, vec![single.clone()], cues.clone(), None);
        let mut pose = Pose::rest(&skeleton);
        let mut heard = 0;
        for _ in 0..200 {
            player.advance(&skeleton, &clips, delta, &mut pose, |_| heard += 1);
        }
        assert_eq!(heard, 1, "{delta}");
    }
}

#[test]
fn a_single_motion_ends_and_stays() {
    let skeleton = person();
    let clips = [swing(0.4)];
    let once = State {
        looped: false,
        ..state(Motion::Clip(0))
    };
    let mut player = Player::new(&skeleton, vec![once], Vec::new(), None);
    let mut pose = Pose::rest(&skeleton);
    let ended: Vec<_> = (0..80)
        .map(|_| player.advance(&skeleton, &clips, FRAME, &mut pose, |_| {}).ended)
        .collect();
    assert!(!ended[50] && ended[70] && player.phase() == 1.0);
}

#[test]
fn a_plane_of_clips_gives_each_its_own_place() {
    let places = [
        vec2(0.0, 0.0),
        vec2(0.0, 2.0),
        vec2(2.0, 0.0),
        vec2(-2.0, 0.0),
        vec2(0.0, -2.0),
    ];
    let plane = Motion::Plane(places.iter().copied().zip(0..).collect());
    let mut shares = [(0, 0.0); MOST_CLIPS];
    for (index, place) in places.iter().enumerate() {
        plane.shares(*place, &[], &mut shares);
        assert!((shares[index].1 - 1.0).abs() < 1e-5);
    }
    plane.shares(vec2(0.0, 1.0), &[], &mut shares);
    assert!((shares[0].1 - 0.5).abs() < 1e-5 && (shares[1].1 - 0.5).abs() < 1e-5);
    plane.shares(vec2(7.0, 3.0), &[], &mut shares);
    let sum: f32 = shares.iter().map(|(_, share)| share).sum();
    assert!((sum - 1.0).abs() < 1e-5);
}

#[test]
fn a_fallen_body_gets_up_from_where_it_lies() {
    let skeleton = person();
    let clips = [swing(0.4)];
    let mut player = Player::new(&skeleton, vec![state(Motion::Clip(0))], Vec::new(), None);
    let mut pose = Pose::rest(&skeleton);
    player.advance(&skeleton, &clips, FRAME, &mut pose, |_| {});
    let mut fallen = Pose::rest(&skeleton);
    fallen.joints[0].position = vec3(0.3, 0.2, 0.0);
    fallen.joints[0].rotation = Quat::from_rotation_x(FRAC_PI_2);
    player.resume(&fallen, 0, 0.5);
    player.advance(&skeleton, &clips, 1e-4, &mut pose, |_| {});
    let hips = pose.joints[0];
    assert!(hips.position.distance(vec3(0.3, 0.2, 0.0)) < 1e-3);
    assert!(hips.rotation.dot(fallen.joints[0].rotation).abs() > 0.9999);
    for _ in 0..40 {
        player.advance(&skeleton, &clips, FRAME, &mut pose, |_| {});
    }
    assert!(pose.joints[0].position.distance(Vec3::Y) < 1e-4);
}

#[test]
#[ignore = "timing"]
fn cost_of_a_person() {
    use crate::{Gaze, Goal, Ground, Limb, Stance, joint_named};
    let skeleton = person();
    let find = |name| joint_named(&skeleton, name).unwrap();
    let clips = [walk(1.5, 1.0), swing(0.3)];
    let line = Motion::Line(vec![(0.0, 0), (1.0, 1)]);
    let mut player = Player::new(&skeleton, vec![state(line)], Vec::new(), Some(0));
    player.aim(vec2(0.5, 0.0));
    let legs = ["ankle", "other_ankle"].map(|name| Limb::new(&skeleton, find(name), Vec3::Z).unwrap());
    let arm = Limb::new(&skeleton, find("hand"), Vec3::NEG_Z).unwrap();
    let mut stance = Stance::new(&skeleton, 0, &legs);
    let gaze = Gaze::new(&skeleton, &[(find("neck"), 0.4), (find("head"), 0.6)], Vec3::Z).unwrap();
    let mut pose = Pose::rest(&skeleton);
    let mut spent = [0.0; 3];
    for _ in 0..20_000 {
        let start = std::time::Instant::now();
        player.advance(&skeleton, &clips, FRAME, &mut pose, |_| {});
        spent[0] += start.elapsed().as_secs_f64();
        let start = std::time::Instant::now();
        pose.stand(&skeleton, &mut stance, FRAME, |place| {
            Some(Ground {
                height: place.x * 0.3,
                normal: Vec3::Y,
            })
        });
        spent[1] += start.elapsed().as_secs_f64();
        let start = std::time::Instant::now();
        pose.look(&skeleton, &gaze, vec3(2.0, 1.0, 3.0), 1.0);
        pose.reach(&skeleton, &arm, &Goal::at(vec3(0.4, 1.4, 0.3)));
        spent[2] += start.elapsed().as_secs_f64();
    }
    let [play, stand, reach] = spent.map(|spent| spent * 1e6 / 20_000.0);
    println!("player {play:.2} us, feet {stand:.2} us, gaze and arm {reach:.2} us");
}
