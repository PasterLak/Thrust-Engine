use crate::{BodyDesc, JointDesc, JointKind, JointState, Motor, RigidBodies, Shape, Surroundings};
use std::f32::consts::{FRAC_PI_2, TAU};
use thrust_core::math::{I64Vec3, Quat, Vec3, vec3};
use thrust_core::world::Shift;

const FRAME: f32 = 1.0 / 60.0;
const PULL: f32 = 9.81;

fn world() -> RigidBodies {
    let mut bodies = RigidBodies::new(0.2, 1.7);
    bodies.surround(Surroundings {
        water: None,
        fastest: 100.0,
    });
    bodies
}

fn add(bodies: &mut RigidBodies, shape: &Shape, position: Vec3, mass: f32, drag: f32) -> usize {
    let desc = BodyDesc {
        rotation: Quat::IDENTITY,
        position,
        mass,
        friction: 0.5,
        bounce: 0.0,
        drag,
        buoyancy: 0.0,
    };
    bodies.add(shape, desc)
}

fn ball(bodies: &mut RigidBodies, position: Vec3, mass: f32) -> usize {
    add(bodies, &Shape::ball(Vec3::ZERO, 0.1), position, mass, 0.0)
}

fn beam(bodies: &mut RigidBodies, position: Vec3, half: Vec3, mass: f32) -> usize {
    let corner = |bits: u32| {
        half * vec3(0.0, 1.0, 2.0).map(|bit| if bits >> bit as u32 & 1 == 0 { -1.0 } else { 1.0 })
    };
    let shape = Shape::hull((0..8).map(corner)).unwrap();
    add(bodies, &shape, position, mass, 1.0)
}

fn run(bodies: &mut RigidBodies, seconds: f32) {
    for _ in 0..(seconds / FRAME).round() as u32 {
        bodies.advance(FRAME, None, |_, _| ());
    }
}

fn state(bodies: &RigidBodies, joint: usize) -> JointState {
    bodies.joint(joint).unwrap()
}

fn period(bodies: &mut RigidBodies, joint: usize, middle: f32) -> f32 {
    let (mut crossings, mut time, mut before) = (Vec::new(), 0.0, state(bodies, joint).place - middle);
    while crossings.len() < 5 && time < 30.0 {
        run(bodies, FRAME);
        time += FRAME;
        let now = state(bodies, joint).place - middle;
        if before < 0.0 && now >= 0.0 {
            crossings.push(time - FRAME * now / (now - before));
        }
        before = now;
    }
    (crossings[4] - crossings[0]) / 4.0
}

const AHEAD: JointKind = JointKind::Hinge {
    axis: Vec3::Z,
    limits: None,
};

#[test]
fn a_pendulum_swings_as_long_as_the_book_says() {
    let mut bodies = world();
    let angle = 0.1f32;
    let weight = ball(&mut bodies, vec3(angle.sin(), -angle.cos(), 0.0), 2.0);
    let joint = bodies
        .join(&JointDesc::to_world(weight, Vec3::ZERO, AHEAD))
        .unwrap();
    let expected = TAU * ((1.0 + 0.4 * 0.01) / PULL).sqrt();
    let found = period(&mut bodies, joint, -angle);
    assert!((found / expected - 1.0).abs() < 0.01, "{found} {expected}");
}

#[test]
fn a_door_stops_at_its_limit_and_friction_holds_it_open() {
    let mut bodies = world();
    let door = ball(&mut bodies, vec3(1.0, 0.0, 0.0), 10.0);
    let kind = JointKind::Hinge {
        axis: Vec3::Y,
        limits: Some([0.0, FRAC_PI_2]),
    };
    let desc = JointDesc {
        friction: 2.0,
        ..JointDesc::to_world(door, Vec3::ZERO, kind)
    };
    let joint = bodies.join(&desc).unwrap();
    bodies.power(
        joint,
        Motor::Speed {
            goal: 2.0,
            most: 50.0,
        },
    );
    run(&mut bodies, 0.4);
    bodies.power(joint, Motor::Off);
    run(&mut bodies, 6.0);
    let open = state(&bodies, joint);
    assert!(
        open.place > 0.5 && open.place < FRAC_PI_2 && open.speed.abs() < 0.01,
        "{open:?}"
    );
    bodies.power(
        joint,
        Motor::Speed {
            goal: 2.0,
            most: 50.0,
        },
    );
    run(&mut bodies, 3.0);
    let end = state(&bodies, joint);
    assert!((end.place - FRAC_PI_2).abs() < 0.03, "{end:?}");
}

#[test]
fn a_crane_arm_holds_only_what_its_motor_can_carry() {
    for (most, holds) in [(5.0 * PULL * 1.1, true), (5.0 * PULL * 0.8, false)] {
        let mut bodies = world();
        let load = beam(&mut bodies, vec3(1.0, 0.0, 0.0), vec3(1.0, 0.1, 0.1), 5.0);
        let joint = bodies
            .join(&JointDesc::to_world(load, Vec3::ZERO, AHEAD))
            .unwrap();
        bodies.power(
            joint,
            Motor::Place {
                goal: 0.0,
                quickness: 30.0,
                most,
            },
        );
        run(&mut bodies, 2.0);
        let place = state(&bodies, joint).place;
        assert_eq!(place.abs() < 0.01, holds, "{most} {place}");
        if holds {
            let load = state(&bodies, joint).load;
            assert!((load / (5.0 * PULL) - 1.0).abs() < 0.05, "{load}");
        }
    }
}

#[test]
fn a_spring_sags_and_swings_by_its_stiffness() {
    let mut bodies = world();
    let weight = ball(&mut bodies, vec3(0.0, -1.0, 0.0), 2.0);
    let spring = |damping| JointKind::Spring {
        length: 1.0,
        stiffness: 200.0,
        damping,
    };
    let top = Vec3::ZERO;
    let desc = JointDesc {
        other_at: top,
        ..JointDesc::to_world(weight, vec3(0.0, -1.0, 0.0), spring(0.5))
    };
    let joint = bodies.join(&desc).unwrap();
    let sag = 1.0 + 2.0 * PULL / 200.0;
    let (found, expected) = (period(&mut bodies, joint, sag), TAU * (2.0f32 / 200.0).sqrt());
    assert!((found / expected - 1.0).abs() < 0.03, "{found} {expected}");
    bodies.part(joint);
    let calm = JointDesc {
        at: vec3(0.0, -sag, 0.0),
        ..desc
    };
    assert!(bodies.joint(joint).is_none() && calm.breaks_at.is_infinite());
    let mut bodies = world();
    let weight = ball(&mut bodies, vec3(0.0, -1.0, 0.0), 2.0);
    let desc = JointDesc {
        body: weight,
        kind: spring(20.0),
        ..desc
    };
    let joint = bodies.join(&desc).unwrap();
    run(&mut bodies, 5.0);
    let rest = state(&bodies, joint);
    assert!((rest.place - sag).abs() < 0.002, "{rest:?}");
    assert!((rest.load / (2.0 * PULL) - 1.0).abs() < 0.02, "{rest:?}");
}

#[test]
fn a_joint_carries_the_weight_and_breaks_above_its_strength() {
    for (breaks_at, holds) in [(120.0, true), (80.0, false)] {
        let mut bodies = world();
        let weight = ball(&mut bodies, vec3(0.0, -0.5, 0.0), 10.0);
        let desc = JointDesc {
            breaks_at,
            ..JointDesc::to_world(weight, Vec3::ZERO, JointKind::Ball)
        };
        let joint = bodies.join(&desc).unwrap();
        run(&mut bodies, 1.0);
        assert_eq!(bodies.take_broken().count(), usize::from(!holds));
        if holds {
            let load = state(&bodies, joint).load;
            assert!((load / (10.0 * PULL) - 1.0).abs() < 0.02, "{load}");
        } else {
            assert!(bodies.joint(joint).is_none());
        }
    }
}

#[test]
fn a_lift_goes_to_its_floor_and_a_second_body_rides_along() {
    let mut bodies = world();
    let cabin = ball(&mut bodies, Vec3::ZERO, 20.0);
    let lamp = ball(&mut bodies, vec3(0.5, 0.0, 0.0), 1.0);
    let rail = JointKind::Slider {
        axis: Vec3::Y,
        limits: Some([0.0, 3.0]),
    };
    let lift = bodies
        .join(&JointDesc::to_world(cabin, Vec3::ZERO, rail))
        .unwrap();
    let hold = JointDesc::between(cabin, lamp, vec3(0.25, 0.0, 0.0), JointKind::Fixed);
    let hold = bodies.join(&hold).unwrap();
    bodies.power(
        lift,
        Motor::Place {
            goal: 2.0,
            quickness: 8.0,
            most: 1000.0,
        },
    );
    let mut places = [Vec3::ZERO; 2];
    for _ in 0..240 {
        bodies.advance(FRAME, None, |body, place| places[body] = place.translation.into());
    }
    let place = state(&bodies, lift).place;
    assert!(
        (place - 2.0).abs() < 0.2 && (places[0].y - place).abs() < 0.01,
        "{place} {places:?}"
    );
    assert!(
        (places[1] - places[0]).distance(vec3(0.5, 0.0, 0.0)) < 0.02,
        "{places:?}"
    );
    let load = state(&bodies, hold).load;
    assert!((load / PULL - 1.0).abs() < 0.05, "{load}");
    bodies.power(
        lift,
        Motor::Speed {
            goal: 3.0,
            most: 1000.0,
        },
    );
    run(&mut bodies, 2.0);
    assert!((state(&bodies, lift).place - 3.0).abs() < 0.02);
}

#[test]
fn joints_move_with_the_origin_and_wrong_ones_are_refused() {
    let mut bodies = world();
    let weight = ball(&mut bodies, vec3(0.0, -1.0, 0.0), 1.0);
    let joint = bodies
        .join(&JointDesc::to_world(weight, Vec3::ZERO, AHEAD))
        .unwrap();
    run(&mut bodies, 0.5);
    bodies.shift(Shift(I64Vec3::new(1024, 0, 0)));
    run(&mut bodies, 0.5);
    assert!(state(&bodies, joint).load < 1.1 * PULL);
    let late = ball(&mut bodies, vec3(3.0, 0.0, 0.0), 1.0);
    let after = bodies
        .join(&JointDesc::to_world(late, vec3(3.0, 1.0, 0.0), JointKind::Ball))
        .unwrap();
    run(&mut bodies, 0.5);
    assert!(state(&bodies, after).load < 1.1 * PULL);
    let bad = [
        JointDesc::to_world(9, Vec3::ZERO, JointKind::Ball),
        JointDesc::between(weight, weight, Vec3::ZERO, JointKind::Ball),
        JointDesc::to_world(
            weight,
            Vec3::ZERO,
            JointKind::Slider {
                axis: Vec3::ZERO,
                limits: None,
            },
        ),
        JointDesc::to_world(
            weight,
            Vec3::ZERO,
            JointKind::Hinge {
                axis: Vec3::X,
                limits: Some([1.0, 0.0]),
            },
        ),
        JointDesc::to_world(
            weight,
            Vec3::ZERO,
            JointKind::Spring {
                length: 1.0,
                stiffness: 0.0,
                damping: 1.0,
            },
        ),
    ];
    for desc in bad {
        assert!(bodies.join(&desc).is_err(), "{desc:?}");
    }
}

#[test]
fn a_motor_between_two_free_bodies_does_not_push_them_away() {
    let mut bodies = world();
    bodies.set_pull(Vec3::ZERO);
    let left = ball(&mut bodies, vec3(-1.0, 0.0, 0.0), 6.0);
    let right = ball(&mut bodies, vec3(1.0, 0.0, 0.0), 2.0);
    let joint = bodies
        .join(&JointDesc::between(left, right, Vec3::ZERO, AHEAD))
        .unwrap();
    bodies.power(
        joint,
        Motor::Place {
            goal: 1.0,
            quickness: 5.0,
            most: 100.0,
        },
    );
    let mut places = [vec3(-1.0, 0.0, 0.0), vec3(1.0, 0.0, 0.0)];
    for _ in 0..180 {
        bodies.advance(FRAME, None, |body, place| places[body] = place.translation.into());
    }
    let middle = (places[0] * 6.0 + places[1] * 2.0) / 8.0;
    assert!(middle.distance(vec3(-0.5, 0.0, 0.0)) < 0.01, "{middle}");
    let bent = state(&bodies, joint);
    assert!((bent.place - 1.0).abs() < 0.01, "{bent:?}");
}

#[test]
fn a_slow_motor_arrives_and_then_sleeps() {
    let mut bodies = world();
    let gate = ball(&mut bodies, Vec3::ZERO, 30.0);
    let rail = JointKind::Slider {
        axis: Vec3::X,
        limits: None,
    };
    let joint = bodies.join(&JointDesc::to_world(gate, Vec3::ZERO, rail)).unwrap();
    bodies.power(
        joint,
        Motor::Place {
            goal: 0.3,
            quickness: 0.5,
            most: 100.0,
        },
    );
    run(&mut bodies, 16.0);
    assert!((state(&bodies, joint).place - 0.3).abs() < 0.003);
    let mut reports = 0;
    run(&mut bodies, 3.0);
    (0..60).for_each(|_| bodies.advance(FRAME, None, |_, _| reports += 1));
    assert_eq!(reports, 0);
}

#[test]
fn an_arm_of_two_links_reaches_out_level_and_carries_its_load() {
    let mut bodies = world();
    let link = vec3(0.5, 0.06, 0.06);
    let upper = beam(&mut bodies, vec3(0.5, 0.0, 0.0), link, 8.0);
    let lower = beam(&mut bodies, vec3(1.5, 0.0, 0.0), link, 4.0);
    let load = beam(&mut bodies, vec3(2.0, -0.5, 0.0), Vec3::splat(0.2), 10.0);
    let shoulder = bodies
        .join(&JointDesc::to_world(upper, Vec3::ZERO, AHEAD))
        .unwrap();
    let elbow = JointDesc::between(upper, lower, vec3(1.0, 0.0, 0.0), AHEAD);
    let elbow = bodies.join(&elbow).unwrap();
    let hook = JointDesc::between(lower, load, vec3(2.0, 0.0, 0.0), JointKind::Ball);
    let hook = bodies.join(&hook).unwrap();
    for (raised, bent) in [(0.0, 0.0), (0.6, -0.9)] {
        let motor = |goal| Motor::Place {
            goal,
            quickness: 4.0,
            most: 2000.0,
        };
        bodies.power(shoulder, motor(raised));
        bodies.power(elbow, motor(bent));
        run(&mut bodies, 12.0);
        let found = [shoulder, elbow].map(|joint| state(&bodies, joint).place);
        assert!(
            (found[0] - raised).abs() < 0.02 && (found[1] - bent).abs() < 0.02,
            "{found:?}"
        );
        let loads = [(shoulder, 22.0), (elbow, 14.0), (hook, 10.0)];
        for (joint, mass) in loads {
            let load = state(&bodies, joint).load;
            assert!((load / (mass * PULL) - 1.0).abs() < 0.2, "{load} {mass}");
        }
    }
}

#[test]
fn a_rusty_hinge_does_not_creep_under_a_load_it_can_hold() {
    let mut bodies = world();
    let arm = beam(&mut bodies, vec3(0.5, 0.0, 0.0), vec3(0.5, 0.05, 0.05), 5.0);
    let desc = JointDesc {
        friction: 40.0,
        ..JointDesc::to_world(arm, Vec3::ZERO, AHEAD)
    };
    let joint = bodies.join(&desc).unwrap();
    run(&mut bodies, 5.0);
    let place = state(&bodies, joint).place;
    assert!(place.abs() < 0.03, "{place}");
}

#[test]
#[ignore = "a timing"]
fn cost() {
    let mut bodies = world();
    for row in 0..200 {
        let place = vec3(row as f32 * 3.0, 0.0, 0.0);
        let arm = beam(&mut bodies, place + Vec3::X * 0.5, vec3(0.5, 0.05, 0.05), 5.0);
        let joint = bodies.join(&JointDesc::to_world(arm, place, AHEAD)).unwrap();
        bodies.power(
            joint,
            Motor::Speed {
                goal: 1.0,
                most: 500.0,
            },
        );
    }
    run(&mut bodies, 1.0);
    let begun = std::time::Instant::now();
    run(&mut bodies, 4.0);
    let step = begun.elapsed().as_secs_f64() * 1e6 / 480.0;
    println!("200 running motors {step:.1} us a step");
    (0..200).for_each(|joint| bodies.power(joint, Motor::Off));
}
