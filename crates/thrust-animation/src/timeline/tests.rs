use super::*;
use crate::testing::{Walk, person, walk};
use thrust_core::math::{Vec2, vec3};

fn story() -> Timeline {
    let toward = |x: f32| Aim::Toward(Curve::still(vec3(x, 1.0, 0.0)));
    Timeline {
        seconds: 4.0,
        takes: vec![
            Take::cut(
                0.0,
                Curve::through(&[
                    (0.0, vec3(0.0, 1.0, 5.0)),
                    (1.0, vec3(1.0, 1.0, 5.0)),
                    (2.0, vec3(0.0, 1.5, 4.0)),
                ]),
                toward(0.0),
            ),
            Take {
                blend: 0.5,
                ..Take::cut(2.0, Curve::still(vec3(4.0, 2.0, 1.0)), toward(1.0))
            },
        ],
        plays: vec![Play::whole(0, 0, 0.0, 2.5), Play::whole(0, 1, 2.0, 4.0)],
        paths: vec![Path {
            actor: 0,
            place: Curve::through(&[(0.0, Vec3::ZERO), (4.0, vec3(0.0, 0.0, 5.0))]),
            turn: Curve::still(Quat::IDENTITY),
        }],
        noises: vec![Noise {
            sound: 7,
            from: 1.0,
            seconds: 2.0,
        }],
        marks: [(0.0, 1), (1.0, 2), (1.004, 3), (3.0, 4), (4.0, 5)]
            .map(|(time, name)| Mark { time, name })
            .to_vec(),
        values: vec![Curve::through(&[(0.0, 0.0), (1.0, 1.0), (4.0, 1.0)])],
    }
}

fn beats(delta: f32) -> Vec<String> {
    let (story, mut director, mut heard) = (story(), Director::default(), Vec::new());
    for _ in 0..(5.0 / delta) as usize {
        director.advance(&story, delta, |beat| {
            heard.push(match beat {
                Beat::Mark(name) => format!("mark {name}"),
                Beat::Sound { sound, start } => {
                    assert!(start <= delta + 1e-3);
                    format!("sound {sound}")
                }
                other => format!("{other:?}"),
            });
        });
    }
    heard
}

#[test]
fn every_frame_rate_brings_the_same_beats_once_and_in_order() {
    let expected = ["mark 1", "mark 2", "sound 7", "mark 3", "mark 4", "mark 5", "End"];
    for delta in [1.0 / 240.0, 1.0 / 60.0, 1.0 / 7.0, 0.5, 5.0] {
        assert_eq!(beats(delta), expected, "{delta}");
    }
}

#[test]
fn a_moment_looks_the_same_however_it_is_reached() {
    let (story, skeleton) = (story(), person());
    let clips = [0.0, 1.3].map(|speed| {
        walk(&Walk {
            velocity: Vec2::Y * speed,
            rooted: false,
            ..Walk::STEADY
        })
    });
    let mut director = Director::default();
    while director.time() < 2.2 {
        director.advance(&story, 0.013, |_| {});
    }
    let time = director.time();
    let mut sought = Director::default();
    let mut sounds = Vec::new();
    sought.seek(&story, time, |beat| sounds.push(beat));
    assert_eq!(sounds.len(), 2);
    assert!(matches!(sounds[1], Beat::Sound { sound: 7, start } if (start - (time - 1.0)).abs() < 1e-5));
    assert_eq!(story.lens(time), story.lens(sought.time()));
    let [mut one, mut two, mut scratch] = [(); 3].map(|()| Pose::rest(&skeleton));
    two.sample(&clips[1], 0.4);
    assert!(story.act(0, time, &skeleton, &clips, [&mut one, &mut scratch]));
    assert!(story.act(0, sought.time(), &skeleton, &clips, [&mut two, &mut scratch]));
    let same = one.joints.iter().zip(&two.joints);
    assert!(same.into_iter().all(|(one, two)| one.rotation == two.rotation));
}

#[test]
fn cameras_cut_blend_and_move_smoothly() {
    let story = story();
    let lens = |time: f32| story.lens(time).unwrap();
    assert_eq!(lens(1.0).eye, vec3(1.0, 1.0, 5.0));
    assert!((lens(0.0).turn * Vec3::NEG_Z).distance(Vec3::NEG_Z) < 1e-5);
    assert!(lens(3.0).eye.distance(vec3(4.0, 2.0, 1.0)) < 1e-5);
    let step = 1.0 / 240.0;
    for index in 0..900 {
        let time = index as f32 * step;
        assert!(lens(time).eye.distance(lens(time + step).eye) < 0.09, "{time}");
    }
    let speed = |time: f32| (lens(time + 1e-2).eye - lens(time).eye) / 1e-2;
    assert!(speed(0.985).distance(speed(1.005)) < 0.2);
}

#[test]
fn a_pause_is_silent_and_goes_on_where_it_stopped() {
    let (story, mut director, mut heard) = (story(), Director::default(), Vec::new());
    director.advance(&story, 1.5, |_| {});
    director.pause(&story, true, |beat| heard.push(beat));
    assert_eq!(director.advance(&story, 1.0, |beat| heard.push(beat)), 1.5);
    director.pause(&story, false, |beat| heard.push(beat));
    assert_eq!(heard, [Beat::Silence, Beat::Sound { sound: 7, start: 0.5 }]);
}
