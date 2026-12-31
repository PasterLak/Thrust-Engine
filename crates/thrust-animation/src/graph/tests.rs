use super::*;
use crate::testing::{Walk, person, walk};
use crate::{Grip, Limb, Motion, Pose, State};
use thrust_core::math::{Affine3A, Quat, Vec2, Vec3, vec2};

const DELTA: f32 = 1.0 / 60.0;
const REST: usize = 0;
const MOVE: usize = 1;
const TURN: usize = 2;
const HIT: usize = 3;
const SPEED: usize = 0;
const TURNING: usize = 1;
const STRIKE: u32 = 4;

fn state(motion: Motion, looped: bool) -> State {
    State {
        motion,
        speed: 1.0,
        looped,
    }
}

fn graph() -> Graph {
    let rules = vec![
        Rule::new(None, HIT, [When::Called(STRIKE)], 0.1),
        Rule::new(Some(HIT), HIT, [When::Called(STRIKE), When::Past(0.6)], 0.1),
        Rule::new(Some(HIT), REST, [When::Ended], 0.2),
        Rule::new(Some(REST), MOVE, [When::Above(SPEED, 0.1)], 0.25),
        Rule::new(Some(TURN), MOVE, [When::Above(SPEED, 0.1)], 0.25),
        Rule::new(Some(MOVE), REST, [When::Below(SPEED, 0.05), When::Passing], 0.25),
        Rule::new(Some(REST), TURN, [When::Above(TURNING, 0.5)], 0.2),
        Rule::new(Some(TURN), REST, [When::Below(TURNING, 0.1)], 0.2),
    ];
    Graph::new(4, 2, rules).unwrap()
}

fn clips() -> Vec<thrust_asset::Clip> {
    let still = Walk {
        turn: 0.0,
        ..Walk::STEADY
    };
    let ahead = |speed: f32, duration: f32| Walk {
        velocity: vec2(0.0, speed),
        duration,
        ..Walk::STEADY
    };
    let round = Walk {
        turn: 0.8,
        ..ahead(0.4, 0.9)
    };
    [still, ahead(1.4, 0.75), ahead(2.0, 0.5), round]
        .iter()
        .map(walk)
        .collect()
}

fn player() -> Player {
    let states = vec![
        state(Motion::Clip(0), true),
        state(Motion::Gaits(vec![0, 1, 2]), true),
        state(Motion::Clip(3), true),
        state(Motion::Clip(0), false),
    ];
    let skeleton = person();
    let mut player = Player::new(&skeleton, states, Vec::new(), Some(0));
    player.measure(&skeleton, &clips(), [3, 6]);
    player
}

#[test]
fn rules_are_taken_in_order_and_calls_are_used_once() {
    let (skeleton, clips, graph) = (person(), clips(), graph());
    let (mut player, mut course) = (player(), graph.course());
    let mut pose = Pose::rest(&skeleton);
    let mut last = Step::default();
    let mut seen = Vec::new();
    for frame in 0..240 {
        course.set(SPEED, if (20..60).contains(&frame) { 1.4 } else { 0.0 });
        course.set(TURNING, if (90..110).contains(&frame) { 1.0 } else { 0.0 });
        if frame == 130 || frame == 131 {
            course.call(STRIKE);
        }
        if let Some(rule) = course.follow(&graph, &mut player, last, DELTA) {
            seen.push((frame, rule, player.state()));
        }
        last = player.advance(&skeleton, &clips, DELTA, &mut pose, |_| {});
    }
    assert_eq!(seen.len(), 6, "{seen:?}");
    assert_eq!(
        seen[..5],
        [
            (20, 3, MOVE),
            (75, 5, REST),
            (90, 6, TURN),
            (110, 7, REST),
            (130, 0, HIT)
        ]
    );
    assert_eq!(seen[5].2, REST);
    assert!((180..190).contains(&seen[5].0), "{seen:?}");
}

#[test]
fn a_call_waits_a_moment_and_is_then_forgotten() {
    let (skeleton, clips, graph) = (person(), clips(), graph());
    for (early, again) in [(0.1, true), (0.4, false)] {
        let (mut player, mut course) = (player(), graph.course());
        let mut pose = Pose::rest(&skeleton);
        let mut hits = 0;
        course.call(STRIKE);
        for frame in 0..80 {
            if frame == ((0.6 * 0.9 - early) / DELTA) as i32 {
                course.call(STRIKE);
            }
            hits += usize::from(
                course
                    .follow(&graph, &mut player, Step::default(), DELTA)
                    .is_some(),
            );
            player.advance(&skeleton, &clips, DELTA, &mut pose, |_| {});
        }
        assert_eq!(hits, 1 + usize::from(again), "{early}");
    }
}

#[test]
fn wrong_rules_are_named() {
    let wrong = |rule: Rule| Graph::new(2, 1, vec![rule]).unwrap_err().to_string();
    let never = [When::Ended];
    assert!(wrong(Rule::new(None, 5, never, 0.1)).contains("state"));
    assert!(wrong(Rule::new(Some(0), 1, [], 0.1)).contains("condition"));
    assert!(wrong(Rule::new(None, 1, [When::Above(3, 0.0)], 0.1)).contains("value"));
    assert!(wrong(Rule::new(None, 1, [When::Called(32)], 0.1)).contains("call"));
}

#[test]
fn a_character_starts_turns_and_stops_without_sliding_feet() {
    let (skeleton, clips, graph) = (person(), clips(), graph());
    let (mut player, mut course) = (player(), graph.course());
    let legs = [3, 6].map(|foot| Limb::new(&skeleton, foot, Vec3::Z).unwrap());
    let mut grip = Grip::new(legs, [3, 6]);
    let mut pose = Pose::rest(&skeleton);
    let (mut place, mut yaw, mut last) = (Vec3::ZERO, 0.0f32, Step::default());
    let mut feet = [None::<Vec3>; 2];
    let (mut slid, mut worst, mut walked) = (0.0f32, 0.0f32, 0.0f32);
    for frame in 0..900 {
        let wish: f32 = match frame {
            60..300 => 1.4,
            300..480 => 1.9,
            600..720 => 1.4,
            _ => 0.0,
        };
        course.set(SPEED, wish);
        course.set(TURNING, if (500..590).contains(&frame) { 1.0 } else { 0.0 });
        player.aim(Vec2::new(0.0, wish));
        course.follow(&graph, &mut player, last, DELTA);
        last = player.advance(&skeleton, &clips, DELTA, &mut pose, |_| {});
        let offset = Quat::from_rotation_y(yaw) * last.offset;
        place += offset;
        walked += offset.length();
        yaw += last.yaw + if wish > 0.0 { 0.5 * DELTA } else { 0.0 };
        let actor = Affine3A::from_rotation_translation(Quat::from_rotation_y(yaw), place);
        let planted = player.planted();
        pose.grip(&skeleton, &mut grip, &actor, planted, DELTA);
        pose.place(&skeleton);
        for (side, joint) in [3, 6].into_iter().enumerate() {
            let foot = actor.transform_point3(pose.joint(joint).unwrap().translation.into());
            let down = planted[side] >= 0.5;
            let before = std::mem::replace(&mut feet[side], down.then_some(foot));
            if let Some(before) = before.filter(|_| down) {
                let step = ((foot - before) * Vec3::new(1.0, 0.0, 1.0)).length();
                slid += step;
                worst = worst.max(step);
            }
        }
    }
    println!(
        "walked {walked:.1} m, feet slid {slid:.3} m, worst {:.1} mm a frame",
        worst * 1000.0
    );
    assert!(walked > 12.0);
    assert!(slid < walked * 0.003, "{slid} of {walked}");
}
