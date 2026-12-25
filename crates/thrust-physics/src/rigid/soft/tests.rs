use super::*;
use crate::{BodyDesc, Shape, Terrain};
use thrust_core::math::I64Vec3;
use thrust_core::math::vec3;
use thrust_core::world::Shift;

const FRAME: f32 = 1.0 / 60.0;

fn flat() -> RigidBodies {
    let mut bodies = RigidBodies::new(0.3, 1.7);
    bodies.add_terrain(&Terrain {
        heights: &[0.0; 21 * 21],
        columns: 21,
        origin: vec3(-10.0, 0.0, -10.0),
        spacing: 1.0,
    });
    bodies
}

fn ball(radius: f32) -> (Vec<Vec3>, Vec<[u32; 3]>) {
    let (rings, sides) = (12u32, 20u32);
    let mut points = Vec::new();
    for ring in 0..=rings {
        for side in 0..=sides {
            let (down, around) = (
                ring as f32 / rings as f32 * std::f32::consts::PI,
                side as f32 / sides as f32 * std::f32::consts::TAU,
            );
            points.push(vec3(down.sin() * around.cos(), down.cos(), -down.sin() * around.sin()) * radius);
        }
    }
    let mut triangles = Vec::new();
    for ring in 0..rings {
        for side in 0..sides {
            let a = ring * (sides + 1) + side;
            let b = a + sides + 1;
            triangles.extend([[a, b, a + 1], [a + 1, b, b + 1]]);
        }
    }
    (points, triangles)
}

fn slab(half: Vec3) -> (Vec<Vec3>, Vec<[u32; 3]>) {
    let points = (0..8).map(|index| {
        let side = |bit: usize| if index >> bit & 1 == 0 { -1.0 } else { 1.0 };
        vec3(side(0), side(1), side(2)) * half
    });
    let quads = [
        [0, 4, 6, 2],
        [1, 3, 7, 5],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 2, 3, 1],
        [4, 5, 7, 6],
    ];
    let triangles = quads.iter().flat_map(|[a, b, c, d]| [[*a, *b, *c], [*a, *c, *d]]);
    (points.collect(), triangles.collect())
}

fn crate_desc(position: Vec3, mass: f32) -> BodyDesc {
    BodyDesc {
        rotation: Quat::IDENTITY,
        position,
        mass,
        friction: 0.7,
        bounce: 0.0,
        drag: 0.1,
        buoyancy: 0.0,
    }
}

fn run(bodies: &mut RigidBodies, frames: usize) {
    for _ in 0..frames {
        bodies.advance(FRAME, None, |_, _| {});
    }
}

fn height(bodies: &RigidBodies, soft: usize) -> [f32; 2] {
    let edges = |edges: [f32; 2], point: Vec3| [edges[0].min(point.y), edges[1].max(point.y)];
    bodies.soft_points(soft).fold([f32::MAX, f32::MIN], edges)
}

#[test]
fn a_ball_flattens_under_a_crate_keeps_its_volume_and_comes_back() {
    let mut bodies = flat();
    let (points, triangles) = ball(0.3);
    let desc = SoftDesc {
        position: vec3(0.0, 0.32, 0.0),
        mass: 2.0,
        stiffness: 1.2e4,
        ..SoftDesc::default()
    };
    let soft = bodies.add_soft(&points, &triangles, &desc).unwrap();
    run(&mut bodies, 90);
    let [low, high] = height(&bodies, soft);
    assert!(low.abs() < 0.03 && (high - 0.6).abs() < 0.06, "{low} {high}");
    let (corners, _) = slab(vec3(0.4, 0.1, 0.4));
    let lid = bodies.add(
        &Shape::hull(corners.iter().copied()).unwrap(),
        crate_desc(vec3(0.0, 0.8, 0.0), 20.0),
    );
    if let Some(state) = bodies.world.bodies.get_mut(bodies.bodies[lid].handle) {
        state.wake_up(true);
        state.lock_rotations(true, true);
    }
    run(&mut bodies, 240);
    let pressed = height(&bodies, soft);
    let volume = bodies.soft_volume(soft);
    let rest: Vec<Vec3> = points.iter().map(|point| point.normalize()).collect();
    let above = |index: &usize| rest[*index].y > 0.99;
    for index in (0..rest.len()).filter(above) {
        let turned = bodies
            .soft_normals(soft, rest.iter().copied())
            .nth(index)
            .unwrap();
        assert!(turned.y > 0.9 && (turned.length() - 1.0).abs() < 1e-3, "{turned}");
    }
    assert!(pressed[1] < high - 0.03, "{pressed:?}");
    assert!((volume - 1.0).abs() < 0.06, "{volume}");
    if let Some(state) = bodies.world.bodies.get_mut(bodies.bodies[lid].handle) {
        state.set_translation(vector(vec3(5.0, 1.0, 0.0)), true);
    }
    run(&mut bodies, 240);
    let free = height(&bodies, soft);
    assert!((free[1] - free[0] - (high - low)).abs() < 0.02, "{free:?}");
}

fn middle_of(bodies: &RigidBodies, soft: usize) -> f32 {
    let near = bodies.soft_points(soft).filter(|point| point.length() < 1.2);
    let near: Vec<f32> = near
        .filter(|point| point.x.hypot(point.z) < 0.15)
        .map(|point| point.y)
        .collect();
    near.iter().sum::<f32>() / near.len() as f32
}

fn panel(yields: f32) -> (RigidBodies, usize) {
    let mut bodies = RigidBodies::new(0.3, 1.7);
    let side = 9u32;
    let mut points = Vec::new();
    for layer in [-0.02f32, 0.02] {
        for row in 0..side {
            for column in 0..side {
                let place = |index: u32| index as f32 / (side - 1) as f32 - 0.5;
                points.push(vec3(place(column), 1.0 + layer, place(row)));
            }
        }
    }
    let at = |layer: u32, row: u32, column: u32| (layer * side + row) * side + column;
    let mut triangles = Vec::new();
    for row in 0..side - 1 {
        for column in 0..side - 1 {
            let quad = |layer| {
                [
                    at(layer, row, column),
                    at(layer, row + 1, column),
                    at(layer, row + 1, column + 1),
                    at(layer, row, column + 1),
                ]
            };
            let [a, b, c, d] = quad(1);
            triangles.extend([[a, b, c], [a, c, d]]);
            let [a, b, c, d] = quad(0);
            triangles.extend([[a, c, b], [a, d, c]]);
        }
    }
    let mut wall = |from: [u32; 2], to: [u32; 2]| {
        let [a, b] = [at(0, from[0], from[1]), at(0, to[0], to[1])];
        let [c, d] = [at(1, from[0], from[1]), at(1, to[0], to[1])];
        triangles.extend([[a, b, d], [a, d, c]]);
    };
    for index in 0..side - 1 {
        let (next, last) = (index + 1, side - 1);
        wall([0, next], [0, index]);
        wall([last, index], [last, next]);
        wall([index, 0], [next, 0]);
        wall([next, last], [index, last]);
    }
    let desc = SoftDesc {
        mass: 8.0,
        cell: 0.12,
        stiffness: 4e6,
        fullness: 0.3,
        damping: 1.0,
        yields,
        deepest: 0.8,
        ..SoftDesc::default()
    };
    let soft = bodies.add_soft(&points, &triangles, &desc).unwrap();
    let corners = [(-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5)];
    for (x, z) in corners {
        assert!(bodies.hold_soft(soft, vec3(x, 1.0, z), 0.16, None) > 0);
    }
    (bodies, soft)
}

#[test]
fn a_struck_panel_of_metal_stays_dented_and_one_of_rubber_does_not() {
    let left = [0.02, 0.0].map(|yields| {
        let (mut bodies, soft) = panel(yields);
        run(&mut bodies, 60);
        let before = middle_of(&bodies, soft);
        bodies.strike_soft(soft, vec3(0.0, 1.0, 0.0), Vec3::Y * -25.0, 0.25);
        run(&mut bodies, 240);
        before - middle_of(&bodies, soft)
    });
    assert!(left[0] > 0.03, "{left:?}");
    assert!(left[1].abs() < 0.01, "{left:?}");
}

#[test]
fn a_resting_ball_sleeps_and_moves_with_the_origin() {
    let mut bodies = flat();
    let (points, triangles) = ball(0.3);
    let desc = SoftDesc {
        position: vec3(0.0, 0.31, 0.0),
        ..SoftDesc::default()
    };
    let soft = bodies.add_soft(&points, &triangles, &desc).unwrap();
    run(&mut bodies, 600);
    assert!(bodies.is_quiet(Vec3::Y * -500.0));
    assert!(!bodies.soft_moves(soft));
    let before: Vec<Vec3> = bodies.soft_points(soft).collect();
    let shift = Shift(I64Vec3::new(1, 0, 2));
    bodies.shift(shift);
    run(&mut bodies, 30);
    let after = bodies.soft_points(soft);
    assert!(
        after
            .zip(before)
            .all(|(after, before)| (after + shift.meters()).distance(before) < 0.01)
    );
}

#[test]
#[ignore = "timing"]
fn cost_of_soft_balls() {
    let (points, triangles) = ball(0.3);
    let mut bodies = flat();
    for index in 0..10 {
        let desc = SoftDesc {
            position: vec3((index % 5) as f32 - 2.0, 1.0 + (index / 5) as f32, 0.0),
            stiffness: 1.2e4,
            ..SoftDesc::default()
        };
        bodies.add_soft(&points, &triangles, &desc).unwrap();
    }
    let body = &bodies.softs[0];
    println!(
        "{} nodes, {} cells, {} feelers for a ball",
        body.gel.nodes.len(),
        body.gel.cells.len(),
        body.feelers.len()
    );
    let start = std::time::Instant::now();
    run(&mut bodies, 120);
    println!(
        "10 balls {:.2} ms for a frame",
        start.elapsed().as_secs_f64() * 1e3 / 120.0
    );
}
