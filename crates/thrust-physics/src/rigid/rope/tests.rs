use super::*;
use crate::{BodyDesc, Shape};
use thrust_core::math::{Quat, vec3};

pub fn world() -> RigidBodies {
    RigidBodies::new(0.3, 1.7)
}

pub fn crate_at(bodies: &mut RigidBodies, position: Vec3, half: f32, mass: f32) -> usize {
    let corners = (0..8).map(|index| {
        let side = |bit: usize| if index >> bit & 1 == 0 { -half } else { half };
        vec3(side(0), side(1), side(2))
    });
    let shape = Shape::hull(corners).expect("a box has a hull");
    let desc = BodyDesc {
        rotation: Quat::IDENTITY,
        position,
        mass,
        friction: 0.6,
        bounce: 0.0,
        drag: 0.2,
        buoyancy: 1.0,
    };
    bodies.add(&shape, desc)
}

pub fn run(bodies: &mut RigidBodies, seconds: f32) {
    for _ in 0..(seconds * 60.0) as usize {
        bodies.advance(1.0 / 60.0, None, |_, _| {});
    }
}

pub fn long(bodies: &RigidBodies, rope: usize) -> f32 {
    let points = bodies.rope_points(rope);
    points
        .clone()
        .zip(points.skip(1))
        .map(|(a, b)| a.distance(b))
        .sum()
}

pub fn middle(bodies: &RigidBodies, body: usize) -> Vec3 {
    bodies.bodies[body].now.1
}

#[test]
fn a_thin_rope_carries_a_heavy_crate_and_rests() {
    let mut bodies = world();
    let load = crate_at(&mut bodies, vec3(0.0, 2.7, 0.0), 0.3, 200.0);
    let rope = bodies.add_rope(&RopeDesc {
        ends: [vec3(0.0, 5.0, 0.0), vec3(0.0, 3.0, 0.0)],
        holds: [Hold::Place, Hold::Body(load)],
        mass: 0.2,
        ..RopeDesc::default()
    });
    run(&mut bodies, 8.0);
    let height = middle(&bodies, load).y;
    assert!((height - 2.7).abs() < 0.02, "{height}");
    assert!(
        (long(&bodies, rope) - 2.0).abs() < 0.02,
        "{}",
        long(&bodies, rope)
    );
    assert!(!bodies.rope_moves(rope));
    bodies.set_rope_length(rope, 1.0);
    run(&mut bodies, 0.1);
    assert!(middle(&bodies, load).y > 2.72);
    run(&mut bodies, 10.0);
    let height = middle(&bodies, load).y;
    assert!((height - 3.7).abs() < 0.05, "{height}");
}

#[test]
fn a_pendulum_keeps_its_time() {
    let mut bodies = world();
    let load = crate_at(&mut bodies, vec3(0.3, 2.0, 0.0), 0.05, 5.0);
    bodies.add_rope(&RopeDesc {
        ends: [vec3(0.0, 5.0, 0.0), vec3(0.3, 2.0, 0.0)],
        holds: [Hold::Place, Hold::Body(load)],
        mass: 0.02,
        damping: 0.0,
        ..RopeDesc::default()
    });
    let mut crossings = Vec::new();
    let mut before = 0.3;
    for frame in 0..1200 {
        run(&mut bodies, 1.0 / 60.0 + 1e-4);
        let now = middle(&bodies, load).x;
        if before > 0.0 && now <= 0.0 {
            crossings.push(frame as f32 / 60.0);
        }
        before = now;
    }
    let periods = (crossings.len() - 1) as f32;
    let period = (crossings[crossings.len() - 1] - crossings[0]) / periods;
    let wanted = std::f32::consts::TAU * (3.015_f32 / super::super::GRAVITY).sqrt();
    assert!((period / wanted - 1.0).abs() < 0.03, "{period} {wanted}");
}

#[test]
fn a_loose_rope_hangs_as_a_catenary_and_lies_over_a_bar() {
    let mut bodies = world();
    let rope = bodies.add_rope(&RopeDesc {
        ends: [vec3(-1.0, 3.0, 0.0), vec3(1.0, 3.0, 0.0)],
        holds: [Hold::Place, Hold::Place],
        length: 3.0,
        damping: 2.0,
        ..RopeDesc::default()
    });
    run(&mut bodies, 8.0);
    let lowest = bodies
        .rope_points(rope)
        .map(|point| point.y)
        .fold(f32::MAX, f32::min);
    assert!((3.0 - lowest - 1.0).abs() < 0.03, "{lowest}");
    bodies.add_wall(vec3(0.0, 1.0, 0.0), vec3(0.2, 0.1, 1.0), 0.0);
    let over = bodies.add_rope(&RopeDesc {
        ends: [vec3(-0.9, 1.3, 0.0), vec3(1.1, 1.3, 0.0)],
        holds: [Hold::Free; 2],
        pieces: 40,
        friction: 1.0,
        damping: 2.0,
        ..RopeDesc::default()
    });
    run(&mut bodies, 4.0);
    let points: Vec<Vec3> = bodies.rope_points(over).collect();
    let top = points.iter().map(|point| point.y).fold(f32::MIN, f32::max);
    assert!((top - 1.12).abs() < 0.03, "{top}");
    assert!(
        points[0].y < 0.7 && points[40].y < 0.7,
        "{} {}",
        points[0],
        points[40]
    );
}

#[test]
fn two_bodies_pull_each_other_and_a_cut_frees_them() {
    let mut bodies = world();
    bodies.add_wall(vec3(0.0, 0.0, 0.0), vec3(10.0, 0.5, 10.0), 0.0);
    let heavy = crate_at(&mut bodies, vec3(0.0, 0.81, 0.0), 0.3, 50.0);
    let light = crate_at(&mut bodies, vec3(2.0, 0.81, 0.0), 0.3, 5.0);
    let rope = bodies.add_rope(&RopeDesc {
        ends: [vec3(0.3, 0.8, 0.0), vec3(1.7, 0.8, 0.0)],
        holds: [Hold::Body(heavy), Hold::Body(light)],
        length: 1.5,
        ..RopeDesc::default()
    });
    run(&mut bodies, 3.0);
    for step in 0..60 {
        bodies.set_rope_length(rope, 1.5 - step as f32 * 0.01);
        run(&mut bodies, 0.05);
    }
    let (a, b) = (middle(&bodies, heavy), middle(&bodies, light));
    assert!(a.x.abs() < 0.05 && b.x < 1.65, "{a} {b}");
    assert!(bodies.rope_is_whole(rope) && bodies.cut_rope(rope, (a + b) * 0.5));
    assert!(!bodies.rope_is_whole(rope));
    let before = middle(&bodies, light);
    run(&mut bodies, 2.0);
    assert!(middle(&bodies, light).distance(before) < 0.1);
}

#[test]
fn too_much_weight_tears_a_rope() {
    let mut bodies = world();
    let falls = |bodies: &mut RigidBodies, x: f32, mass: f32| {
        let load = crate_at(bodies, vec3(x, 3.0, 0.0), 0.2, mass);
        let rope = bodies.add_rope(&RopeDesc {
            ends: [vec3(x, 5.0, 0.0), vec3(x, 3.2, 0.0)],
            holds: [Hold::Place, Hold::Body(load)],
            strength: 300.0,
            ..RopeDesc::default()
        });
        run(bodies, 2.0);
        (!bodies.rope_is_whole(rope), bodies.rope_tension(rope))
    };
    let (torn, tension) = falls(&mut bodies, 0.0, 10.0);
    assert!(!torn && (tension - 105.0).abs() < 15.0, "{tension}");
    assert!(falls(&mut bodies, 3.0, 40.0).0);
}

#[test]
fn a_tube_fits_its_triangles_and_a_shift_is_not_felt() {
    let desc = RopeDesc {
        ends: [vec3(0.0, 3.0, 0.0), vec3(0.5, 3.0, 0.2)],
        holds: [Hold::Place; 2],
        length: 1.0,
        radius: 0.004,
        ..RopeDesc::default()
    };
    let (mut still, mut moved) = (world(), world());
    let (a, b) = (still.add_rope(&desc), moved.add_rope(&desc));
    run(&mut still, 1.0);
    run(&mut moved, 0.5);
    let shift = vec3(100.0, 0.0, -50.0);
    moved.shift_ropes(shift);
    run(&mut moved, 0.5);
    let pairs = still.rope_points(a).zip(moved.rope_points(b));
    let away = pairs.map(|(a, b)| (a - shift).distance(b)).fold(0.0, f32::max);
    assert!(away < 0.02, "{away}");
    let (mut points, mut normals) = (Vec::new(), Vec::new());
    still.rope_tube(a, 6, &mut points, &mut normals);
    let triangles = desc.tube_triangles(6);
    assert_eq!(points.len(), 24 * 2 * 6);
    let most = triangles.iter().flatten().max().map(|most| *most as usize);
    assert_eq!(most, Some(points.len() - 1));
    for [a, b, c] in triangles {
        let [a, b, c] = [a, b, c].map(|corner| corner as usize);
        let face = (points[b] - points[a]).cross(points[c] - points[a]);
        assert!(face.dot(normals[a] + normals[b] + normals[c]) > 0.0);
    }
}

#[test]
fn a_rope_pulls_but_never_pushes() {
    let mut bodies = world();
    bodies.add_wall(vec3(0.0, -0.5, 0.0), vec3(5.0, 0.5, 5.0), 0.0);
    let load = crate_at(&mut bodies, vec3(0.0, 0.21, 0.0), 0.2, 10.0);
    let rope = bodies.add_rope(&RopeDesc {
        ends: [vec3(0.0, 2.4, 0.0), vec3(0.0, 0.4, 0.0)],
        holds: [Hold::Place, Hold::Body(load)],
        ..RopeDesc::default()
    });
    run(&mut bodies, 1.0);
    bodies.release(load, Vec3::Y * 4.0, Vec3::ZERO);
    let mut highest = 0.0_f32;
    for _ in 0..60 {
        run(&mut bodies, 1.0 / 60.0 + 1e-4);
        highest = highest.max(middle(&bodies, load).y);
        assert!(long(&bodies, rope) < 2.03, "{}", long(&bodies, rope));
    }
    assert!(highest > 0.85, "{highest}");
}

#[test]
#[ignore = "benchmark"]
fn bench_loaded_ropes() {
    let hanging = || {
        let mut bodies = world();
        for index in 0..100 {
            let x = index as f32;
            let load = crate_at(&mut bodies, vec3(x, 2.7, 0.0), 0.2, 20.0);
            bodies.add_rope(&RopeDesc {
                ends: [vec3(x - 1.0, 5.0, 0.0), vec3(x, 2.9, 0.0)],
                holds: [Hold::Place, Hold::Body(load)],
                damping: 0.0,
                ..RopeDesc::default()
            });
        }
        run(&mut bodies, 0.5);
        bodies
    };
    thrust_counting::bench_fresh("physics/60 steps of 100 loaded ropes", hanging, |bodies| {
        run(bodies, 0.5);
    });
}

#[test]
#[ignore = "benchmark"]
fn bench_crates() {
    let stacked = || {
        let mut bodies = world();
        bodies.add_wall(vec3(70.0, -0.5, 0.0), vec3(90.0, 0.5, 10.0), 0.0);
        for index in 0..1000 {
            let [column, level] = [index % 200, index / 200].map(|step| step as f32);
            let shift = level * 0.05;
            let place = vec3(column * 0.7 + shift, 0.3 + level * 0.6, shift);
            let body = crate_at(&mut bodies, place, 0.2, 20.0);
            bodies.release(body, Vec3::ZERO, Vec3::ZERO);
        }
        bodies
    };
    let height = |bodies: &RigidBodies| bodies.bodies[999].now.1.y;
    thrust_counting::bench_fresh("physics/60 steps of 1000 falling crates", stacked, |bodies| {
        run(bodies, 0.5);
        assert!(height(bodies) < 2.6);
    });
    let resting = || {
        let mut bodies = stacked();
        run(&mut bodies, 6.0);
        let states = &bodies.world.bodies;
        assert!(states.iter().filter(|(_, state)| state.is_sleeping()).count() >= 1000);
        let last = crate_at(&mut bodies, vec3(-5.0, 8.0, 0.0), 0.2, 20.0);
        bodies.release(last, Vec3::ZERO, Vec3::ZERO);
        bodies
    };
    let name = "physics/60 steps of 1 falling and 1000 resting crates";
    thrust_counting::bench_fresh(name, resting, |bodies| {
        run(bodies, 0.5);
        assert!(bodies.bodies[1000].now.1.y < 7.5);
    });
}
