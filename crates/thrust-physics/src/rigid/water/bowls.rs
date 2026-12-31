use crate::{RigidBodies, WaterDesc};
use std::time::Instant;
use thrust_core::math::{Vec3, vec3};
use thrust_spatial::FieldDesc;

const OUTLINE: [[f32; 2]; 11] = [
    [0.0, 0.0],
    [0.3, 0.02],
    [0.5, 0.15],
    [0.6, 0.35],
    [0.64, 0.6],
    [0.6, 0.6],
    [0.56, 0.37],
    [0.46, 0.18],
    [0.28, 0.06],
    [0.1, 0.04],
    [0.0, 0.04],
];

fn bowl(around: u32) -> (Vec<Vec3>, Vec<[u32; 3]>) {
    let turn = |step: u32| step as f32 / around as f32 * std::f32::consts::TAU;
    let ring = |step| OUTLINE.map(|[r, y]| vec3(r * turn(step).cos(), y, r * turn(step).sin()));
    let points = (0..around).flat_map(ring).collect();
    let rows = OUTLINE.len() as u32;
    let square = |step: u32, row: u32| {
        let [a, b] = [step, (step + 1) % around].map(|step| step * rows + row);
        [[a, a + 1, b + 1], [a, b + 1, b]]
    };
    let squares = (0..around).flat_map(|step| (0..rows - 1).flat_map(move |row| square(step, row)));
    (points, squares.collect())
}

fn filled(around: u32, measured: bool) -> (f32, usize, f64) {
    let mut bodies = RigidBodies::new(0.3, 1.7);
    let (points, triangles) = bowl(around);
    let solid = bodies.add_solid(Vec3::Y, points, triangles).unwrap();
    if measured {
        bodies.measure_solid(&solid, &FieldDesc::default()).unwrap();
    }
    let water = bodies.add_water(&WaterDesc {
        most: 2500,
        ..WaterDesc::default()
    });
    let poured = bodies.fill(water, vec3(-0.3, 1.2, -0.3), vec3(0.3, 1.75, 0.3));
    let start = Instant::now();
    for _ in 0..120 {
        bodies.advance(1.0 / 60.0, None, |_, _| ());
    }
    let spent = start.elapsed().as_secs_f64() * 1e3 / 120.0;
    let drops = bodies.water_drops(water);
    let kept = drops.filter(|drop| drop.y > 1.0 && drop.y < 1.65).count();
    (kept as f32 / poured as f32, poured, spent)
}

#[test]
fn a_bowl_of_triangles_with_a_field_holds_water() {
    let (kept, poured, _) = filled(48, true);
    assert!(poured > 500 && kept > 0.97, "{kept} of {poured}");
}

fn over_hills(side: u32) -> (Vec3, f64) {
    let mut bodies = RigidBodies::new(0.3, 1.7);
    let place = |index: u32| {
        let [x, z] = [index % (side + 1), index / (side + 1)].map(|step| step as f32 * 0.5);
        let half = side as f32 * 0.25;
        vec3(x - half, (x * 0.7).sin() * (z * 0.9).cos() * 0.3, z - half)
    };
    let points: Vec<_> = (0..(side + 1).pow(2)).map(place).collect();
    let square = |index: u32| {
        let row = side + 1;
        let a = index / side * row + index % side;
        [[a, a + row, a + 1], [a + 1, a + row, a + row + 1]]
    };
    let triangles = (0..side * side).flat_map(square).collect();
    bodies.add_solid(Vec3::ZERO, points, triangles).unwrap();
    let water = bodies.add_water(&WaterDesc {
        most: 2500,
        ..WaterDesc::default()
    });
    bodies.fill(water, vec3(-0.3, 4.0, -0.3), vec3(0.3, 4.6, 0.3));
    let start = Instant::now();
    for _ in 0..90 {
        bodies.advance(1.0 / 60.0, None, |_, _| ());
    }
    let spent = start.elapsed().as_secs_f64() * 1e3 / 90.0;
    (bodies.water_drops(water).sum(), spent)
}

#[test]
#[ignore = "a measurement"]
fn cost_of_water_over_hills() {
    for side in [40, 400] {
        let (sum, spent) = over_hills(side);
        println!("{side} squares a side: {spent:.2} ms, places add up to {sum}");
    }
}

#[test]
#[ignore = "a measurement"]
fn cost_of_water_in_a_bowl() {
    for around in [48, 400, 2000] {
        for measured in [false, true] {
            let (kept, poured, spent) = filled(around, measured);
            let triangles = around * (OUTLINE.len() as u32 - 1) * 2;
            println!(
                "{triangles} triangles, field {measured}: {poured} drops, {kept:.3} kept, {spent:.2} ms"
            );
        }
    }
}
