#![allow(clippy::unwrap_used)]

mod support;

use support::{REACH, built, floor, put};
use thrust_core::math::{Vec3, vec2, vec3};
use thrust_navigation::{Costs, Gaze, Hunt, Mesh, Patrol, Scenery, Shape, flee, follow};

fn room() -> Mesh {
    let mut scenery = Scenery::new(Shape::default());
    floor(&mut scenery, [0.0, 0.0], [20.0, 20.0]);
    put(&mut scenery, vec3(9.0, 0.0, 9.0), vec3(11.0, 2.0, 11.0));
    built(&mut scenery)
}

#[test]
fn a_patrol_goes_round_or_back_and_forth() {
    let posts = [0.0, 1.0, 2.0].map(|x| vec3(x, 0.0, 0.0));
    let walk = |back: bool| {
        let mut patrol = Patrol {
            back,
            ..Patrol::default()
        };
        let mut seen = vec![patrol.step(&posts, false, 1.0, 0.5).unwrap().x as i32];
        while seen.len() < 7 {
            if let Some(post) = patrol.step(&posts, true, 1.0, 0.5) {
                seen.push(post.x as i32);
            }
        }
        seen
    };
    assert_eq!(walk(false), [0, 1, 2, 0, 1, 2, 0]);
    assert_eq!(walk(true), [0, 1, 2, 1, 0, 1, 2]);
    assert_eq!(Patrol::default().step(&[], true, 1.0, 0.5), None);
}

#[test]
fn eyes_have_range_angle_and_walls() {
    let gaze = Gaze::default();
    let mut open = |_: Vec3, _: Vec3| true;
    assert!(gaze.sees(Vec3::ZERO, Vec3::Z, vec3(1.0, 0.0, 10.0), &mut open));
    assert!(!gaze.sees(Vec3::ZERO, Vec3::Z, vec3(1.0, 0.0, 30.0), &mut open));
    assert!(!gaze.sees(Vec3::ZERO, Vec3::Z, vec3(1.0, 0.0, -10.0), &mut open));
    assert!(gaze.sees(Vec3::ZERO, Vec3::Z, vec3(0.0, 0.0, -1.0), &mut open));
    assert!(!gaze.sees(Vec3::ZERO, Vec3::Z, Vec3::Z * 5.0, &mut |_, _| false));
}

#[test]
fn followers_keep_their_seat_and_the_scared_leave_corners() {
    let mesh = room();
    let costs = Costs::default();
    let leader = mesh.nearest(vec3(5.0, 0.0, 5.0), REACH).unwrap();
    let seat = follow(&mesh, &leader, Vec3::X, vec2(1.0, 2.0), &costs);
    assert!(seat.distance(vec3(3.0, 0.0, 6.0)) < 0.01, "{seat}");
    let mut spot = mesh.nearest(vec3(1.0, 0.0, 1.0), REACH).unwrap();
    let threat = vec3(3.0, 0.0, 3.0);
    for _ in 0..3 {
        let next = flee(&mesh, &spot, threat, 6.0, &costs);
        spot = mesh.nearest(next, REACH).unwrap();
    }
    assert!(spot.place.distance(threat) > 6.0, "{spot:?}");
}

#[test]
fn a_hunter_searches_around_the_last_place_and_gives_up() {
    let mesh = room();
    let costs = Costs::default();
    let last = vec3(6.0, 0.0, 10.0);
    let mut hunt = Hunt::new(last, 10.0);
    hunt.see(last, Vec3::ZERO);
    assert_eq!(hunt.step(&mesh, false, &costs, 0.1), Some(last));
    let mut places = Vec::new();
    while let Some(place) = hunt.step(&mesh, true, &costs, 1.0) {
        assert!(mesh.nearest(place, Vec3::splat(0.05)).is_some());
        places.push(place);
    }
    assert!(places.len() == 9 && places.windows(2).all(|pair| pair[0].distance(pair[1]) > 1.0));
}
