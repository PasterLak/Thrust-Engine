use super::*;
use crate::library::{GLANCES, Rig, Shot, Weights};
use crate::testing::{Walk, person, walk};
use thrust_asset::Clip;
use thrust_core::math::{Quat, Vec2, Vec3, vec2};

const FRAME: f32 = 1.0 / 60.0;
const RIG: Rig = Rig {
    root: 0,
    hips: 0,
    feet: [3, 6],
};

fn recorded(turns: &[f32]) -> Vec<Clip> {
    let mut clips = vec![walk(&Walk {
        velocity: Vec2::ZERO,
        ..Walk::STEADY
    })];
    for speed in [1.3, 2.4] {
        for turn in turns {
            clips.push(walk(&Walk {
                velocity: vec2(0.0, speed),
                duration: if speed < 2.0 { 0.9 } else { 0.7 },
                turn: *turn,
                ..Walk::STEADY
            }));
        }
    }
    clips
}

fn library(clips: &[Clip]) -> Library {
    let shots: Vec<_> = (0..clips.len()).map(|clip| Shot { clip, looped: true }).collect();
    Library::new(&person(), clips, &shots, RIG, &Weights::default()).unwrap()
}

fn quickest(clip: &Clip) -> f32 {
    let skeleton = person();
    let (mut one, mut two) = (Pose::rest(&skeleton), Pose::rest(&skeleton));
    let mut most = 0.0f32;
    for frame in 0..(clip.duration / FRAME) as usize {
        one.sample(clip, frame as f32 * FRAME);
        two.sample(clip, (frame + 1) as f32 * FRAME);
        for (now, old) in one.joints.iter().zip(&two.joints) {
            most = most.max(now.rotation.angle_between(old.rotation));
        }
    }
    most
}

#[test]
fn boxes_skip_only_frames_that_are_worse() {
    let clips = recorded(&[-1.5, -0.7, 0.0, 0.7, 1.5]);
    let library = library(&clips);
    for step in 0..60 {
        let angle = step as f32 * 0.4;
        let wish = vec2(angle.sin(), angle.cos()) * (step % 5) as f32 * 0.6;
        let way = Way::toward(vec2(0.0, 1.0), wish, wish.normalize_or(Vec2::Y), 0.3);
        let query = library.query(step * 3 % library.frames(), &way);
        let (cost, _) = library.nearest(&query, (f32::MAX, 0));
        let slow = (0..library.frames()).map(|frame| library.cost(&query, frame));
        assert_eq!(cost, slow.fold(f32::MAX, f32::min));
    }
}

#[test]
fn the_body_stands_walks_runs_and_turns_as_wished() {
    let skeleton = person();
    let clips = recorded(&[-1.5, 0.0, 1.5]);
    let library = library(&clips);
    let mut matcher = Matcher::new(&skeleton, &library, 0);
    let mut pose = Pose::rest(&skeleton);
    let (mut yaw, mut place, mut velocity) = (0.0f32, Vec3::ZERO, Vec2::ZERO);
    let mut before = pose.clone();
    let mut jump = 0.0f32;
    let wishes = [
        (0.0, 0.0, 0),
        (1.3, 0.0, 2),
        (2.4, 0.0, 5),
        (1.3, 1.5, 3),
        (1.3, -1.5, 1),
        (0.0, 0.0, 0),
    ];
    for (speed, turn, expected) in wishes {
        let mut start = (place, yaw);
        for frame in 0..180 {
            if frame == 60 {
                start = (place, yaw);
            }
            let places = GLANCES.map(|time| {
                let angle = turn * time * 0.5;
                vec2(angle.sin(), angle.cos()) * speed * time
            });
            let facings = GLANCES.map(|time| vec2((turn * time).sin(), (turn * time).cos()));
            let way = Way { places, facings };
            let step = matcher.advance(&skeleton, &clips, &library, &way, FRAME, &mut pose);
            place += Quat::from_rotation_y(yaw) * step.offset;
            yaw += step.yaw;
            velocity = vec2(step.offset.x, step.offset.z) / FRAME;
            for (now, old) in pose.joints.iter().zip(&before.joints) {
                let shown = matcher.changes > 1 || frame > 0;
                jump = jump.max(f32::from(shown) * now.rotation.angle_between(old.rotation));
            }
            before.copy_from(&pose);
        }
        assert_eq!(matcher.playing().0, expected, "{speed} m/s, {turn} rad/s");
        assert!((velocity.length() - speed).abs() < 0.2, "{velocity} for {speed}");
        let turned = (yaw - start.1) / 2.0;
        assert!((turned - turn).abs() < 0.1, "{turned} for {turn}");
    }
    let own = clips.iter().map(quickest).fold(0.0, f32::max);
    assert!(jump < own * 1.3, "{jump}, {own} in the clips");
    assert!(matcher.changes < 30, "{}", matcher.changes);
}

#[test]
#[ignore = "timing"]
fn cost_of_a_search() {
    let turns: Vec<_> = (0..200).map(|index| (index as f32 * 0.37).sin() * 2.0).collect();
    let library = library(&recorded(&turns));
    let start = std::time::Instant::now();
    let rounds = 20_000;
    for step in 0..rounds {
        let angle = step as f32 * 0.4;
        let wish = vec2(angle.sin(), angle.cos()) * (step % 5) as f32 * 0.6;
        let way = Way::toward(vec2(0.0, 1.0), wish, wish.normalize_or(Vec2::Y), 0.3);
        let query = library.query(step * 7 % library.frames(), &way);
        std::hint::black_box(library.nearest(&query, (f32::MAX, 0)));
    }
    println!(
        "{} frames, {} KB: {:.2} us for a search",
        library.frames(),
        library.bytes() / 1024,
        start.elapsed().as_secs_f64() * 1e6 / f64::from(rounds as u32)
    );
}
