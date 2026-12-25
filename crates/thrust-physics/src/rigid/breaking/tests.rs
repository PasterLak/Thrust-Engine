use super::*;
use crate::BodyDesc;
use thrust_core::math::vec3;

const SIDE: usize = 5;
const FRAME: f32 = 1.0 / 60.0;

fn cube(half: f32) -> [Vec3; 8] {
    std::array::from_fn(|index| {
        let side = |bit: usize| if index >> bit & 1 == 0 { -half } else { half };
        vec3(side(0), side(1), side(2))
    })
}

fn wall(anchored: bool, strength: f32) -> (RigidBodies, usize) {
    let mut bodies = RigidBodies::new(0.2, 1.7);
    bodies.add_wall(vec3(0.0, -0.5, 0.0), vec3(30.0, 0.5, 30.0), 0.0);
    let piece = |index: usize| {
        let center = vec3(
            (index % SIDE) as f32 * 0.2,
            (index / SIDE) as f32 * 0.2 + 0.1,
            0.0,
        );
        Piece {
            anchored: anchored && index < SIDE,
            ..Piece::new(&cube(0.1), center, 2.0).unwrap()
        }
    };
    let pieces: Vec<_> = (0..SIDE * SIDE).map(piece).collect();
    let mut seams = Vec::new();
    for index in 0..SIDE * SIDE {
        for (next, fits) in [
            (index + 1, index % SIDE + 1 < SIDE),
            (index + SIDE, index + SIDE < SIDE * SIDE),
        ] {
            if fits {
                seams.push(Seam {
                    pieces: [index, next],
                    middle: (pieces[index].center + pieces[next].center) * 0.5,
                    strength,
                });
            }
        }
    }
    let desc = BreakDesc {
        rotation: Quat::IDENTITY,
        position: Vec3::ZERO,
        friction: 0.7,
        bounce: 0.0,
        drag: 0.1,
        buoyancy: 1.0,
        reach: 0.45,
    };
    let id = bodies.add_breakable(&pieces, &seams, &desc);
    (bodies, id)
}

fn places(bodies: &mut RigidBodies, id: usize) -> Vec<Vec3> {
    let mut places = vec![Vec3::ZERO; SIDE * SIDE];
    let found = &mut bodies.breakables[id].told;
    found.fill(None);
    bodies.pieces(id, |piece, place| places[piece] = place.translation.into());
    places
}

#[test]
fn a_wall_stands_until_it_is_struck() {
    let (mut bodies, id) = wall(true, 6.0);
    let before = places(&mut bodies, id);
    (0..120).for_each(|_| bodies.advance(FRAME, None, |_, _| {}));
    assert_eq!(before, places(&mut bodies, id));
    let whole = bodies.seams(id);
    assert_eq!(bodies.strike(id, vec3(0.4, 0.9, 0.0), Vec3::Z * 3.0, 0.3), 0);
    assert!(bodies.strike(id, vec3(0.4, 0.9, 0.0), Vec3::Z * 40.0, 0.35) > 2);
    assert!(bodies.seams(id) < whole);
    (0..180).for_each(|_| bodies.advance(FRAME, None, |_, _| {}));
    let after = places(&mut bodies, id);
    assert!(after[SIDE * 4 + 2].y < 0.3, "{}", after[SIDE * 4 + 2]);
    assert!(after[SIDE * 4 + 2].z > 0.1);
    for piece in 0..SIDE {
        assert_eq!(before[piece], after[piece]);
    }
}

#[test]
fn what_loses_its_hold_falls_as_one() {
    let (mut bodies, id) = wall(true, 40.0);
    for x in 0..SIDE {
        bodies.strike(id, vec3(x as f32 * 0.2, 0.2, 0.0), Vec3::X * 70.0, 0.09);
    }
    let leader = bodies.piece_body(id, SIDE);
    assert!((SIDE..SIDE * SIDE).all(|piece| bodies.piece_body(id, piece) == leader));
    assert_ne!(bodies.piece_body(id, 0), leader);
    bodies.kick(leader, vec3(0.4, 0.9, 0.0), Vec3::Z * 25.0);
    let start = places(&mut bodies, id);
    (0..20).for_each(|_| bodies.advance(FRAME, None, |_, _| {}));
    let now = places(&mut bodies, id);
    assert!(now[SIDE * 4].z > 0.1);
    let apart = |places: &[Vec3]| places[SIDE].distance(places[SIDE * SIDE - 1]);
    assert!((apart(&start) - apart(&now)).abs() < 1e-3);
}

#[test]
fn a_heavy_ball_goes_through_and_a_light_one_does_not() {
    let run = |mass: f32| {
        let (mut bodies, id) = wall(true, 8.0);
        let whole = bodies.seams(id);
        let ball = bodies.add(
            &Shape::ball(Vec3::ZERO, 0.12),
            BodyDesc {
                rotation: Quat::IDENTITY,
                position: vec3(0.4, 0.6, -2.0),
                mass,
                friction: 0.5,
                bounce: 0.1,
                drag: 0.0,
                buoyancy: 1.0,
            },
        );
        bodies.surround(crate::Surroundings {
            water: None,
            fastest: 60.0,
        });
        bodies.release(ball, Vec3::Z * 20.0, Vec3::ZERO);
        (0..40).for_each(|_| bodies.advance(FRAME, None, |_, _| {}));
        (whole - bodies.seams(id), bodies.place(ball).translation.z)
    };
    let (light, stopped) = run(0.05);
    assert_eq!(light, 0);
    assert!(stopped < 0.0, "{stopped}");
    let (heavy, through) = run(8.0);
    assert!(heavy > 3, "{heavy}");
    assert!(through > 0.5, "{through}");
}

#[test]
fn a_crate_falls_apart_on_the_ground() {
    let (mut bodies, id) = wall(false, 40.0);
    let whole = bodies.seams(id);
    (0..60).for_each(|_| bodies.advance(FRAME, None, |_, _| {}));
    assert_eq!(bodies.seams(id), whole);
    let body = bodies.piece_body(id, 0);
    bodies.put(body, Quat::from_rotation_z(0.5), vec3(0.0, 6.0, 0.0));
    (0..240).for_each(|_| bodies.advance(FRAME, None, |_, _| {}));
    assert!(bodies.seams(id) < whole);
    assert!(
        places(&mut bodies, id)
            .iter()
            .all(|place| place.y > 0.0 && place.y < 1.2)
    );
}
