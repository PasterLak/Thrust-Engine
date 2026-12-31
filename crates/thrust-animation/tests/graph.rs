#![allow(clippy::unwrap_used)]

use thrust_animation::{Graph, Motion, Player, Pose, Rule, State, Step, When};
use thrust_asset::{Channel, Clip, Interpolation, Joint, Local, Skeleton, Track};
use thrust_core::math::{Quat, Vec3};
use thrust_counting::allocations_and_frees;

fn limb() -> (Skeleton, Clip) {
    let joint = |index: usize| Joint {
        name: String::new(),
        parent: index.checked_sub(1),
        rest: Local {
            position: Vec3::Y * 0.3,
            ..Local::IDENTITY
        },
    };
    let skeleton = Skeleton {
        joints: (0..6).map(joint).collect(),
        ..Skeleton::default()
    };
    let times: Vec<f32> = (0..=20).map(|key| key as f32 * 0.05).collect();
    let turn = |time: &f32| Quat::from_rotation_x((time * std::f32::consts::TAU).sin() * 0.4);
    let track = |joint| Track {
        joint,
        times: times.clone(),
        interpolation: Interpolation::Linear,
        channel: Channel::Rotation(times.iter().map(turn).collect()),
    };
    let clip = Clip {
        name: String::new(),
        duration: 1.0,
        tracks: (0..6).map(track).collect(),
    };
    (skeleton, clip)
}

#[test]
fn a_graph_changes_states_without_the_heap() {
    let (skeleton, clip) = limb();
    let clips = [clip.clone(), clip];
    let state = |clip| State {
        motion: Motion::Clip(clip),
        speed: 1.0,
        looped: true,
    };
    let rules = vec![
        Rule::new(None, 1, [When::Called(3)], 0.1),
        Rule::new(Some(0), 1, [When::Above(0, 0.5)], 0.1),
        Rule::new(Some(1), 0, [When::Below(0, 0.5), When::Passing], 0.1),
    ];
    let graph = Graph::new(2, 1, rules).unwrap();
    let mut player = Player::new(&skeleton, vec![state(0), state(1)], Vec::new(), None);
    let (mut course, mut pose) = (graph.course(), Pose::rest(&skeleton));
    let (mut last, mut changes, mut calls) = (Step::default(), 0, 0);
    for frame in 0..2000 {
        if frame == 100 {
            calls = allocations_and_frees();
        }
        course.set(0, if frame / 60 % 2 == 0 { 1.0 } else { 0.0 });
        if frame % 170 == 0 {
            course.call(3);
        }
        changes += usize::from(course.follow(&graph, &mut player, last, 1.0 / 60.0).is_some());
        last = player.advance(&skeleton, &clips, 1.0 / 60.0, &mut pose, |_| {});
    }
    assert_eq!(allocations_and_frees() - calls, 0);
    assert!(changes > 25, "{changes}");
}
