use super::tests::{crate_at, long, middle, run, world};
use super::*;
use thrust_core::math::vec3;

fn closest(bodies: &RigidBodies, [a, b]: [usize; 2], skip: usize) -> f32 {
    let dense = |rope: usize| {
        let points: Vec<Vec3> = bodies.rope_points(rope).collect();
        let fine = points.windows(2).enumerate().flat_map(|(piece, pair)| {
            (0..8).map(move |step| (piece, pair[0].lerp(pair[1], step as f32 / 8.0)))
        });
        fine.collect::<Vec<_>>()
    };
    let (one, other) = (dense(a), dense(b));
    let pairs = one
        .iter()
        .flat_map(|first| other.iter().map(move |second| (first, second)));
    pairs
        .filter(|((first, _), (second, _))| a != b || first.abs_diff(*second) > skip)
        .map(|((_, first), (_, second))| first.distance(*second))
        .fold(f32::MAX, f32::min)
}

fn arch(bodies: &mut RigidBodies, rope: usize) {
    for node in &mut bodies.ropes[rope].chain.nodes {
        node.place.y = 4.0 - node.place.y;
        node.before = node.place;
    }
}

fn hooked(touch: bool, mass: f32) -> (RigidBodies, [usize; 2], usize) {
    let mut bodies = world();
    bodies.let_ropes_touch(touch);
    let load = crate_at(&mut bodies, vec3(0.0, 1.7, 0.0), 0.3, mass);
    let rope = |ends, holds| RopeDesc {
        ends,
        holds,
        length: 2.2,
        pieces: 40,
        damping: 1.0,
        ..RopeDesc::default()
    };
    let high = bodies.add_rope(&rope(
        [vec3(-0.3, 4.0, 0.0), vec3(0.3, 4.0, 0.0)],
        [Hold::Place; 2],
    ));
    let low = bodies.add_rope(&RopeDesc {
        ends: [vec3(0.0, 2.0, -0.3), vec3(0.0, 2.0, 0.3)],
        holds: [Hold::Body(load); 2],
        ..rope([Vec3::ZERO; 2], [Hold::Free; 2])
    });
    arch(&mut bodies, low);
    (bodies, [high, low], load)
}

#[test]
fn two_loops_hold_a_heavy_crate() {
    for mass in [2.0, 60.0] {
        let (mut bodies, ropes, load) = hooked(true, mass);
        run(&mut bodies, 6.0);
        let height = middle(&bodies, load).y;
        let near = closest(&bodies, ropes, 0);
        assert!((1.5..1.7).contains(&height), "{height}");
        assert!((0.024..0.034).contains(&near), "{near}");
        run(&mut bodies, 6.0);
        let later = middle(&bodies, load).y;
        assert!((later - height).abs() < 0.01, "{height} {later}");
        for rope in ropes {
            assert!((long(&bodies, rope) - 2.2).abs() < 0.03);
        }
    }
    let (mut bodies, _, load) = hooked(false, 2.0);
    run(&mut bodies, 1.5);
    assert!(middle(&bodies, load).y < 0.0);
}

#[test]
fn a_sling_around_a_bar_carries() {
    for shared in [false, true] {
        let mut bodies = world();
        bodies.add_wall(vec3(0.0, 2.9, 0.0), vec3(1.0, 0.05, 0.05), 0.0);
        let loads = [-0.3, 0.3].map(|z| {
            crate_at(
                &mut bodies,
                vec3(0.0, 1.7, if shared { 0.0 } else { z }),
                0.2,
                10.0,
            )
        });
        let ends = [vec3(0.0, 2.0, -0.3), vec3(0.0, 2.0, 0.3)];
        let low = bodies.add_rope(&RopeDesc {
            ends,
            holds: [Hold::Body(loads[0]), Hold::Body(loads[usize::from(!shared)])],
            length: 2.2,
            pieces: 40,
            damping: 1.0,
            ..RopeDesc::default()
        });
        arch(&mut bodies, low);
        for _ in 0..5 {
            run(&mut bodies, 1.0);
            let height = middle(&bodies, loads[0]).y;
            assert!((height - 1.65).abs() < 0.04, "{shared} {height}");
            assert!((long(&bodies, low) - 2.2).abs() < 0.03);
        }
    }
}

#[test]
fn two_ropes_side_by_side_share_a_crate() {
    let mut bodies = world();
    bodies.let_ropes_touch(true);
    let load = crate_at(&mut bodies, vec3(0.0, 1.7, 0.0), 0.3, 40.0);
    for x in [-0.012, 0.012] {
        bodies.add_rope(&RopeDesc {
            ends: [vec3(x, 4.0, 0.0), vec3(x, 2.0, 0.0)],
            holds: [Hold::Place, Hold::Body(load)],
            ..RopeDesc::default()
        });
    }
    run(&mut bodies, 8.0);
    let height = middle(&bodies, load).y;
    assert!((height - 1.7).abs() < 0.02, "{height}");
    assert!(!bodies.rope_moves(0) && !bodies.rope_moves(1));
}

#[test]
fn a_rope_lies_over_a_tight_one_and_both_rest() {
    let mut bodies = world();
    bodies.let_ropes_touch(true);
    let tight = bodies.add_rope(&RopeDesc {
        ends: [vec3(-1.0, 2.0, 0.0), vec3(1.0, 2.0, 0.0)],
        holds: [Hold::Place; 2],
        ..RopeDesc::default()
    });
    let over = bodies.add_rope(&RopeDesc {
        ends: [vec3(0.05, 2.1, -0.6), vec3(0.0, 2.1, 0.6)],
        holds: [Hold::Free; 2],
        damping: 2.0,
        ..RopeDesc::default()
    });
    run(&mut bodies, 8.0);
    let points: Vec<Vec3> = bodies.rope_points(over).collect();
    assert!(points[12].y > 1.9 && points[0].y < 1.7 && points[24].y < 1.7);
    assert!(!bodies.rope_moves(over) && !bodies.rope_moves(tight));
}

#[test]
fn a_fast_rope_does_not_pass_through() {
    for speed in [5.0, 20.0, 40.0] {
        let mut bodies = world();
        bodies.let_ropes_touch(true);
        bodies.add_rope(&RopeDesc {
            ends: [vec3(0.0, 1.0, 0.0), vec3(0.0, 3.0, 0.0)],
            holds: [Hold::Place; 2],
            ..RopeDesc::default()
        });
        let thrown = bodies.add_rope(&RopeDesc {
            ends: [vec3(-0.5, 2.0, 1.0), vec3(0.5, 2.0, 1.0)],
            holds: [Hold::Free; 2],
            ..RopeDesc::default()
        });
        for node in &mut bodies.ropes[thrown].chain.nodes {
            node.velocity = Vec3::Z * -speed;
        }
        for _ in 0..20 {
            run(&mut bodies, 1.0 / 60.0 + 1e-4);
        }
        let points: Vec<Vec3> = bodies.rope_points(thrown).collect();
        let fixed: Vec<Vec3> = bodies.rope_points(0).collect();
        assert!(points[12].z > fixed[12].z, "{speed}");
    }
}

#[test]
fn a_falling_rope_makes_a_heap() {
    let heap = |touch: bool| {
        let mut bodies = world();
        bodies.let_ropes_touch(touch);
        bodies.add_wall(vec3(0.0, -0.5, 0.0), vec3(5.0, 0.5, 5.0), 0.0);
        let rope = bodies.add_rope(&RopeDesc {
            ends: [vec3(0.0, 0.3, 0.0), vec3(0.02, 3.3, 0.01)],
            holds: [Hold::Free; 2],
            pieces: 80,
            damping: 1.0,
            ..RopeDesc::default()
        });
        run(&mut bodies, 10.0);
        let highest = bodies.rope_points(rope).map(|point| point.y).fold(0.0, f32::max);
        let near = closest(&bodies, [rope; 2], 3);
        (highest, near, bodies.rope_moves(rope))
    };
    let (highest, near, moves) = heap(true);
    assert!(highest > 0.04 && highest < 0.4 && near > 0.02 && !moves);
    assert!(heap(false).1 < near);
}

#[test]
#[ignore = "benchmark"]
fn bench_touching_ropes() {
    let woven = |touch| {
        let mut bodies = world();
        bodies.let_ropes_touch(touch);
        for index in 0..100 {
            let x = index as f32 * 0.2;
            bodies.add_rope(&RopeDesc {
                ends: [vec3(x, 3.0, -1.0), vec3(x, 3.0, 1.0)],
                holds: [Hold::Place; 2],
                damping: 0.0,
                length: 2.5,
                ..RopeDesc::default()
            });
        }
        for index in 0..10 {
            let z = index as f32 * 0.1 - 0.5;
            bodies.add_rope(&RopeDesc {
                ends: [vec3(-0.5, 3.2, z), vec3(20.5, 3.2, z)],
                holds: [Hold::Free; 2],
                pieces: 210,
                damping: 0.0,
                ..RopeDesc::default()
            });
        }
        run(&mut bodies, 0.5);
        bodies
    };
    for (name, touch) in [
        ("physics/30 steps of 4500 pieces of rope", false),
        ("physics/30 steps of 4500 pieces of rope that touch", true),
    ] {
        thrust_counting::bench_fresh(name, || woven(touch), |bodies| run(bodies, 0.25));
    }
}
