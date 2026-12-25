use super::*;
use crate::{BodyDesc, Shape};
use thrust_core::math::{Quat, vec3};

const WIDE: f32 = 0.2;
const TALL: f32 = 0.4;
const THIN: f32 = 0.005;
const SPACING: f32 = 0.04;

fn tank() -> (RigidBodies, usize) {
    let mut bodies = RigidBodies::new(0.3, 1.7);
    bodies.add_wall(Vec3::Y * -0.5, vec3(5.0, 0.5, 5.0), 0.0);
    bodies.add_wall(vec3(0.0, 0.5 - THIN, 0.0), vec3(WIDE, THIN, WIDE), 0.0);
    for side in [-1.0, 1.0] {
        let away = side * (WIDE + THIN);
        let middle = 0.5 + TALL * 0.5;
        let half = vec3(THIN, TALL * 0.5, WIDE + 2.0 * THIN);
        bodies.add_wall(vec3(away, middle, 0.0), half, 0.0);
        bodies.add_wall(vec3(0.0, middle, away), vec3(half.z, half.y, half.x), 0.0);
    }
    let water = bodies.add_water(&WaterDesc {
        spacing: SPACING,
        ..WaterDesc::default()
    });
    (bodies, water)
}

fn run(bodies: &mut RigidBodies, seconds: f32) {
    for _ in 0..(seconds * 60.0) as usize {
        bodies.advance(1.0 / 60.0, None, |_, _| ());
    }
}

fn within(place: Vec3) -> bool {
    place.x.abs() < WIDE && place.z.abs() < WIDE && place.y > 0.5
}

fn level(bodies: &RigidBodies, water: usize) -> f32 {
    let inside = || bodies.water_drops(water).filter(|drop| within(*drop));
    inside().map(|drop| drop.y - 0.5).sum::<f32>() / inside().count() as f32 * 2.0
}

#[test]
fn a_tank_fills_to_the_right_level_and_keeps_all_of_it() {
    let (mut bodies, water) = tank();
    let mut poured = 0;
    let wanted = 700;
    while poured < wanted {
        let from = [vec3(0.05, 1.2, 0.02), Vec3::Y * -1.5];
        poured += bodies.pour(water, from, 0.06, 1.0 / 60.0);
        run(&mut bodies, 1.0 / 60.0);
    }
    run(&mut bodies, 5.0);
    let kept = bodies.water_drops(water).filter(|drop| within(*drop)).count();
    let expected = kept as f32 * SPACING.powi(3) / (4.0 * WIDE * WIDE);
    let level = level(&bodies, water);
    println!("kept {kept} of {poured}, level {level} for {expected}");
    assert!(kept * 100 > poured * 97);
    assert!((level / expected - 1.0).abs() < 0.08);
    assert!(!bodies.water_moves(water));
}

#[test]
fn a_full_tank_spills_what_it_cannot_hold() {
    let (mut bodies, water) = tank();
    let room = (4.0 * WIDE * WIDE * TALL / SPACING.powi(3)) as usize;
    bodies.fill(water, vec3(-WIDE, 0.5, -WIDE), vec3(WIDE, 0.5 + TALL, WIDE));
    let mut poured = 0;
    while poured < 500 {
        poured += bodies.pour(water, [vec3(0.0, 1.2, 0.0), Vec3::Y * -1.0], 0.06, 1.0 / 60.0);
        run(&mut bodies, 1.0 / 60.0);
    }
    run(&mut bodies, 3.0);
    let kept = bodies.water_drops(water).filter(|drop| within(*drop)).count();
    let below = bodies.water_drops(water).filter(|drop| drop.y < 0.1).count();
    println!("kept {kept} of room for {room}, {below} on the floor");
    assert!((kept as f32 / room as f32 - 1.0).abs() < 0.12);
    assert!(below > 300);
}

#[test]
fn wood_floats_and_iron_sinks() {
    let (mut bodies, water) = tank();
    bodies.fill(water, vec3(-WIDE, 0.5, -WIDE), vec3(WIDE, 0.78, WIDE));
    let half = 0.07;
    let corners = (0..8).map(|index| {
        let side = |bit: usize| if index >> bit & 1 == 0 { -half } else { half };
        vec3(side(0), side(1), side(2))
    });
    let shape = Shape::hull(corners).unwrap();
    let volume = 8.0 * half * half * half;
    let mut drop = |x: f32, density: f32| {
        let body = bodies.add(
            &shape,
            BodyDesc {
                rotation: Quat::IDENTITY,
                position: vec3(x, 0.95, 0.0),
                mass: volume * density,
                friction: 0.5,
                bounce: 0.0,
                drag: 0.1,
                buoyancy: 0.0,
            },
        );
        bodies.release(body, Vec3::ZERO, Vec3::ZERO);
        body
    };
    let (wood, iron) = (drop(-0.1, 400.0), drop(0.1, 5000.0));
    run(&mut bodies, 5.0);
    let [wood, iron] = [wood, iron].map(|body| Vec3::from(bodies.place(body).translation).y - 0.5);
    let level = level(&bodies, water);
    println!("wood {wood}, iron {iron}, level {level}");
    assert!((iron - half).abs() < 0.03);
    assert!((wood + half - level) > 0.03 && wood - half < level - 0.02);
}

#[test]
fn the_skin_holds_the_volume_of_the_drops() {
    let mut skin = Skin::new(&SkinDesc {
        low: Vec3::splat(-0.2),
        high: Vec3::splat(0.6),
        cell: 0.03,
        spacing: SPACING,
        quads: 8000,
    })
    .unwrap();
    let drops = (0..1000).map(|index| {
        let cell = vec3(
            (index % 10) as f32,
            (index / 10 % 10) as f32,
            (index / 100) as f32,
        );
        (cell + 0.5) * SPACING
    });
    let count = skin.wrap(drops);
    let volume = skin.volume();
    println!("{count} quads, volume {volume}");
    assert!((volume / 0.064 - 1.0).abs() < 0.1);
    for [one, two, three, _] in skin.quads() {
        let flat = (two[0] - one[0]).cross(three[0] - one[0]);
        assert!(flat.dot(one[1]) > -1e-6);
    }
}

#[test]
#[ignore = "measurement"]
fn cost_of_water() {
    for most in [1000, 4000, 8000] {
        let mut bodies = RigidBodies::new(0.3, 1.7);
        bodies.add_wall(Vec3::Y * -0.5, vec3(5.0, 0.5, 5.0), 0.0);
        for side in [-0.6, 0.6] {
            bodies.add_wall(vec3(side, 0.5, 0.0), vec3(0.01, 0.5, 0.6), 0.0);
            bodies.add_wall(vec3(0.0, 0.5, side), vec3(0.6, 0.5, 0.01), 0.0);
        }
        let water = bodies.add_water(&WaterDesc {
            most,
            ..WaterDesc::default()
        });
        let count = bodies.fill(water, vec3(-0.55, 0.0, -0.55), vec3(0.2, 3.0, 0.55));
        let mut worst = 0.0f64;
        let whole = std::time::Instant::now();
        for _ in 0..60 {
            let start = std::time::Instant::now();
            run(&mut bodies, 1.0 / 60.0);
            worst = worst.max(start.elapsed().as_secs_f64() * 1e3);
        }
        let mean = whole.elapsed().as_secs_f64() * 1e3 / 60.0;
        let mut skin = Skin::new(&SkinDesc {
            low: Vec3::splat(-0.7),
            high: Vec3::splat(0.9),
            cell: 0.04,
            spacing: 0.05,
            quads: 20000,
        })
        .unwrap();
        let start = std::time::Instant::now();
        let quads = skin.wrap(bodies.water_drops(water));
        let wrapped = start.elapsed().as_secs_f64() * 1e3;
        let pairs = bodies.waters[water].drops.pairs.len();
        println!(
            "{count} drops, {pairs} pairs: {mean:.2} ms, worst {worst:.2} ms, skin {wrapped:.2} ms for {quads}"
        );
    }
}
