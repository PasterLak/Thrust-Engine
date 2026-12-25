use super::*;
use crate::{Surroundings, Terrain};

const DELTA: f32 = 1.0 / 60.0;
const HALF: Vec3 = vec3(0.85, 0.35, 2.0);
const REST_HEIGHT: f32 = 0.34 + 0.25 * 0.6;

fn hull() -> Shape {
    let side = |index: usize, bit: usize| if index >> bit & 1 == 0 { -1.0 } else { 1.0 };
    Shape::hull((0..8).map(|index| vec3(side(index, 0), side(index, 1), side(index, 2)) * HALF)).unwrap()
}

fn wheels() -> [WheelDesc; 4] {
    [(-1.0, -1.3), (1.0, -1.3), (-1.0, 1.3), (1.0, 1.3)].map(|(x, z)| WheelDesc {
        mount: vec3(x * 0.8, 0.0, z),
        radius: 0.34,
        travel: 0.25,
        steers: z < 0.0,
        driven: z > 0.0,
        handbrake: z > 0.0,
    })
}

fn car(bodies: &mut RigidBodies, position: Vec3) -> usize {
    bodies.add_vehicle(&VehicleDesc {
        shape: &hull(),
        body: BodyDesc {
            rotation: Quat::IDENTITY,
            position,
            mass: 1200.0,
            friction: 0.4,
            bounce: 0.1,
            drag: 0.0,
            buoyancy: 1.0,
        },
        center: vec3(0.0, -0.2, 0.0),
        wheels: &wheels(),
        sag: 0.4,
        damping: 0.5,
        grip: 1.1,
        force: 8000.0,
        power: 140_000.0,
        fastest: 55.0,
        brake: 16_000.0,
        steering: 0.6,
    })
}

fn world(height: impl Fn(f32) -> f32) -> RigidBodies {
    let mut bodies = RigidBodies::new(0.2, 1.7);
    bodies.surround(Surroundings {
        water: None,
        fastest: 9.0,
    });
    let (columns, rows) = (41, 501);
    let heights: Vec<_> = (0..rows)
        .flat_map(|row| {
            let height = height(row as f32 * 2.0 - 800.0);
            (0..columns).map(move |_| height)
        })
        .collect();
    bodies.add_terrain(&Terrain {
        heights: &heights,
        columns,
        origin: vec3(-40.0, 0.0, -800.0),
        spacing: 2.0,
    });
    bodies
}

fn run(bodies: &mut RigidBodies, car: usize, frames: usize, controls: Controls) {
    bodies.drive(car, controls);
    (0..frames).for_each(|_| bodies.advance(DELTA, None, |_, _| {}));
}

fn place(bodies: &RigidBodies, car: usize) -> Affine3A {
    bodies.place(bodies.vehicle_body(car))
}

const GO: Controls = Controls {
    throttle: 1.0,
    brake: 0.0,
    steer: 0.0,
    handbrake: false,
};
const STOP: Controls = Controls {
    throttle: 0.0,
    brake: 1.0,
    ..GO
};
const NOTHING: Controls = Controls { throttle: 0.0, ..GO };

#[test]
fn a_parked_car_stands_on_its_springs_and_sleeps() {
    let mut bodies = world(|_| 0.0);
    let car = car(&mut bodies, vec3(0.0, 0.7, 0.0));
    run(&mut bodies, car, 600, NOTHING);
    let height = place(&bodies, car).translation.y;
    assert!((height - REST_HEIGHT).abs() < 0.02, "{height}");
    let mut moved = 0;
    (0..30).for_each(|_| bodies.advance(DELTA, None, |_, _| moved += 1));
    assert_eq!(moved, 0);
}

#[test]
fn a_car_speeds_up_to_its_limit_and_brakes_by_its_grip() {
    let mut bodies = world(|_| 0.0);
    let car = car(&mut bodies, vec3(0.0, 0.5, 190.0));
    let mut frames = 0;
    while bodies.vehicle_speed(car) < 27.8 && frames < 900 {
        run(&mut bodies, car, 1, GO);
        frames += 1;
    }
    let seconds = frames as f32 * DELTA;
    assert!((4.0..9.0).contains(&seconds), "{seconds}");
    let from = place(&bodies, car).translation.z;
    run(&mut bodies, car, 360, STOP);
    let way = from - place(&bodies, car).translation.z;
    let ideal = 27.8 * 27.8 / (2.0 * 1.1 * 9.81);
    assert!(way > ideal * 0.95 && way < ideal * 1.5, "{way} {ideal}");
    assert!(bodies.vehicle_speed(car).abs() < 0.05);
    let side = place(&bodies, car).translation.x;
    assert!(side.abs() < 0.5, "{side}");
}

#[test]
fn a_slow_car_turns_on_the_circle_of_its_wheels() {
    let mut bodies = world(|_| 0.0);
    let car = car(&mut bodies, vec3(0.0, 0.5, 0.0));
    let turning = Controls {
        throttle: 0.12,
        steer: 0.5,
        ..GO
    };
    run(&mut bodies, car, 120, turning);
    let mut low = Vec3::MAX;
    let mut high = Vec3::MIN;
    for _ in 0..1500 {
        let speed = bodies.vehicle_speed(car);
        run(
            &mut bodies,
            car,
            1,
            Controls {
                throttle: if speed < 3.0 { 0.15 } else { 0.0 },
                ..turning
            },
        );
        let place = Vec3::from(place(&bodies, car).translation);
        (low, high) = (low.min(place), high.max(place));
    }
    let radius = (high.x - low.x) * 0.5;
    let wanted = 2.6 / 0.3f32.tan();
    assert!((radius / wanted - 1.0).abs() < 0.12, "{radius} {wanted}");
}

#[test]
fn left_is_left() {
    let mut bodies = world(|_| 0.0);
    let car = car(&mut bodies, vec3(0.0, 0.5, 0.0));
    run(
        &mut bodies,
        car,
        120,
        Controls {
            steer: 1.0,
            throttle: 0.4,
            ..GO
        },
    );
    let heading = place(&bodies, car).transform_vector3(Vec3::NEG_Z);
    assert!(heading.x < -0.1, "{heading}");
}

#[test]
fn a_car_climbs_a_hill_and_stays_on_it() {
    let slope = 0.36;
    let mut bodies = world(|z| (-z).max(0.0) * slope);
    let car = car(&mut bodies, vec3(0.0, 0.5, 10.0));
    run(&mut bodies, car, 420, GO);
    let climbed = place(&bodies, car).translation.y;
    assert!(climbed > 8.0, "{climbed}");
    run(&mut bodies, car, 240, STOP);
    let before = place(&bodies, car).translation;
    run(&mut bodies, car, 600, NOTHING);
    let rolled = before.distance(place(&bodies, car).translation);
    assert!(rolled < 0.05, "{rolled}");
}

#[test]
fn a_car_lands_a_jump_on_its_wheels() {
    let ramp = |z: f32| {
        if (-40.0..=-20.0).contains(&z) {
            (-20.0 - z) * 0.2
        } else {
            0.0
        }
    };
    let mut bodies = world(ramp);
    let car = car(&mut bodies, vec3(0.0, 0.5, 40.0));
    let mut flown = 0;
    for _ in 0..600 {
        run(&mut bodies, car, 1, Controls { throttle: 0.6, ..GO });
        flown += usize::from(bodies.wheels(car).all(|wheel| wheel.ground.is_none()));
    }
    assert!(flown > 20, "{flown}");
    let place = place(&bodies, car);
    assert!(place.transform_vector3(Vec3::Y).y > 0.98);
    assert!(
        (place.translation.y - REST_HEIGHT).abs() < 0.15,
        "{}",
        place.translation.y
    );
}

#[test]
fn the_handbrake_lets_the_tail_out() {
    let turned = |handbrake| {
        let mut bodies = world(|_| 0.0);
        let car = car(&mut bodies, vec3(0.0, 0.5, 100.0));
        run(&mut bodies, car, 240, GO);
        run(
            &mut bodies,
            car,
            60,
            Controls {
                steer: 1.0,
                handbrake,
                ..NOTHING
            },
        );
        let heading = place(&bodies, car).transform_vector3(Vec3::NEG_Z);
        let slide = bodies.wheels(car).map(|wheel| wheel.slide).fold(0.0, f32::max);
        ((-heading.x).atan2(-heading.z).abs(), slide)
    };
    let (calm, wild) = (turned(false), turned(true));
    assert!(wild.0 > calm.0 * 1.3, "{calm:?} {wild:?}");
    assert!(wild.1 > 0.2, "{wild:?}");
}

#[test]
fn a_car_backs_up_after_it_stopped() {
    let mut bodies = world(|_| 0.0);
    let car = car(&mut bodies, vec3(0.0, 0.5, 0.0));
    run(&mut bodies, car, 90, GO);
    run(&mut bodies, car, 400, Controls { throttle: -1.0, ..GO });
    let speed = bodies.vehicle_speed(car);
    assert!((-9.5..-6.0).contains(&speed), "{speed}");
}

#[test]
fn equal_drives_end_at_the_same_place() {
    let drive = || {
        let mut bodies = world(|z| (z * 0.1).sin() * 0.3);
        let car = car(&mut bodies, vec3(0.0, 0.8, 50.0));
        run(&mut bodies, car, 300, Controls { steer: 0.2, ..GO });
        place(&bodies, car)
    };
    assert_eq!(drive(), drive());
}
