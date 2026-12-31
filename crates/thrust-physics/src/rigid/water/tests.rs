use super::*;
use crate::{BodyDesc, Cloth, ClothDesc, Shape, SoftDesc, Wind};
use thrust_core::math::{Quat, Vec2, vec3};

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

fn full_tank(drops: usize, spacing: f32) -> (RigidBodies, usize) {
    let (mut bodies, _) = tank();
    let water = bodies.add_water(&WaterDesc {
        spacing,
        most: drops,
        ..WaterDesc::default()
    });
    let high = vec3(WIDE, 0.5 + TALL * 0.6, WIDE);
    bodies.fill(water, vec3(-WIDE, 0.5, -WIDE), high);
    run(&mut bodies, 1.5);
    (bodies, water)
}

fn towel(side: f32, height: f32) -> Cloth {
    let mut towel = Cloth::new(ClothDesc {
        cells: [12; 2],
        size: Vec2::splat(side),
        mass_per_area: 0.2,
        bend_compliance: 0.4,
        hoist: vec3(-side * 0.5, height, -side * 0.5),
        edge: Vec3::Z,
        fly: Vec3::X,
        pole_radius: 0.0,
    });
    towel.loosen();
    towel
}

fn play(bodies: &mut RigidBodies, cloth: &mut Cloth, seconds: f32) {
    let calm = Wind {
        velocity: Vec3::ZERO,
        turbulence: 0.0,
    };
    for _ in 0..(seconds * 60.0) as usize {
        bodies.advance(1.0 / 60.0, None, |_, _| ());
        cloth.advance_among(1.0 / 60.0, calm, bodies);
    }
}

fn middle(cloth: &Cloth) -> Vec3 {
    cloth.positions().iter().sum::<Vec3>() / cloth.positions().len() as f32
}

fn fastest(bodies: &RigidBodies, water: usize) -> f32 {
    let speeds = &bodies.waters.list[water].drops.speeds;
    speeds.iter().map(|speed| speed.length()).fold(0.0, f32::max)
}

#[test]
fn cloth_floats_on_a_tank_instead_of_lying_on_its_bottom() {
    let (mut bodies, water) = full_tank(2000, 0.03);
    let level = 0.5 + level(&bodies, water);
    let mut cloth = towel(0.25, level + 0.1);
    for second in 0..5 {
        play(&mut bodies, &mut cloth, 1.0);
        let fast = fastest(&bodies, water);
        println!("{second}: {} for {level}, drops {fast}", middle(&cloth));
        assert!(fast < 1.5);
    }
    assert!((middle(&cloth).y - level).abs() < 0.05);
}

#[test]
fn a_stream_carries_cloth_along() {
    let far = |wet: bool| {
        let mut bodies = RigidBodies::new(0.3, 1.7);
        bodies.add_wall(Vec3::Y * -0.5, vec3(5.0, 0.5, 5.0), 0.0);
        for side in [-0.3, 0.3] {
            bodies.add_wall(vec3(0.0, 0.2, side), vec3(3.0, 0.2, 0.02), 0.0);
        }
        let water = bodies.add_water(&WaterDesc::default());
        let mut cloth = towel(0.3, 0.02);
        for _ in 0..90 {
            if wet {
                let from = [vec3(-1.0, 0.12, 0.0), Vec3::X * 2.0];
                bodies.pour(water, from, 0.12, 1.0 / 60.0);
            }
            play(&mut bodies, &mut cloth, 0.02);
        }
        middle(&cloth).x
    };
    let [dry, wet] = [false, true].map(far);
    println!("dry {dry}, wet {wet}");
    assert!(wet - dry > 0.35);
}

#[test]
fn a_held_cloth_catches_water() {
    let mut bodies = RigidBodies::new(0.3, 1.7);
    bodies.add_wall(Vec3::Y * -0.5, vec3(5.0, 0.5, 5.0), 0.0);
    let water = bodies.add_water(&WaterDesc::default());
    let mut cloth = towel(0.8, 1.0);
    for index in [0, 12, 13 * 12, 13 * 13 - 1] {
        let place = cloth.positions()[index] * vec3(0.7, 1.0, 0.7);
        cloth.pin(index, Some(place));
    }
    play(&mut bodies, &mut cloth, 1.0);
    let poured = bodies.fill(water, vec3(-0.1, 1.1, -0.1), vec3(0.1, 1.3, 0.1));
    play(&mut bodies, &mut cloth, 3.0);
    let held = bodies.water_drops(water).filter(|drop| drop.y > 0.3).count();
    let lowest = cloth.positions().iter().map(|place| place.y).fold(9.0, f32::min);
    println!(
        "held {held} of {poured}, lowest {lowest}, drops {}",
        fastest(&bodies, water)
    );
    assert!(held * 10 > poured * 8 && lowest > 0.3);
}

fn cube(bodies: &mut RigidBodies, half: f32, density: f32, place: Vec3) -> usize {
    let points: Vec<Vec3> = (0..8)
        .map(|index| {
            let side = |bit: usize| if index >> bit & 1 == 0 { -half } else { half };
            vec3(side(0), side(1), side(2))
        })
        .collect();
    let faces = [
        [0, 2, 1],
        [1, 2, 3],
        [4, 5, 6],
        [5, 7, 6],
        [0, 1, 4],
        [1, 5, 4],
        [2, 6, 3],
        [3, 6, 7],
        [0, 4, 2],
        [2, 4, 6],
        [1, 3, 5],
        [3, 7, 5],
    ];
    let desc = SoftDesc {
        position: place,
        mass: (2.0 * half).powi(3) * density,
        cell: 0.06,
        ..SoftDesc::default()
    };
    bodies.add_soft(&points, &faces, &desc).unwrap()
}

#[test]
fn light_jelly_floats_and_heavy_jelly_sinks() {
    let (mut bodies, water) = full_tank(2000, 0.03);
    let half = 0.06;
    let light = cube(&mut bodies, half, 400.0, vec3(-0.1, 0.9, 0.0));
    let heavy = cube(&mut bodies, half, 3000.0, vec3(0.1, 0.9, 0.0));
    run(&mut bodies, 5.0);
    let [light, heavy] = [light, heavy].map(|soft| {
        println!("volume {}", bodies.soft_volume(soft));
        bodies.soft_points(soft).sum::<Vec3>().y / 8.0 - 0.5
    });
    let level = level(&bodies, water);
    println!(
        "light {light}, heavy {heavy}, level {level}, drops {}",
        fastest(&bodies, water)
    );
    assert!((heavy - half).abs() < 0.03);
    assert!(light + half - level > 0.02 && light - half < level - 0.02);
}

#[test]
#[cfg(feature = "cores")]
fn any_number_of_cores_gives_the_same_water() {
    let play = |cores: usize| {
        let (mut bodies, water) = full_tank(2000, 0.025);
        bodies.use_cores(cores).unwrap();
        cube(&mut bodies, 0.06, 400.0, vec3(-0.1, 0.9, 0.0));
        let mut cloth = towel(0.2, 1.0);
        super::tests::play(&mut bodies, &mut cloth, 1.0);
        let drops: Vec<Vec3> = bodies.water_drops(water).collect();
        (drops, cloth.positions().to_vec())
    };
    let alone = play(1);
    assert!(alone.0.len() > 1000);
    assert!(play(4) == alone && play(7) == alone);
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
    let crews: &[usize] = if cfg!(feature = "cores") { &[1, 4, 8] } else { &[1] };
    let sizes = [1000, 4000, 8000];
    for (most, cores) in sizes
        .iter()
        .flat_map(|most| crews.iter().map(move |cores| (*most, *cores)))
    {
        let mut bodies = RigidBodies::new(0.3, 1.7);
        if cores > 1 {
            bodies.use_cores(cores).unwrap();
        }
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
        let shares = &bodies.waters.list[water].drops.shares;
        let pairs: usize = shares.iter().map(|share| share.pairs.len()).sum();
        println!(
            "{count} drops, {cores} cores, {pairs} pairs: {mean:.2} ms, worst {worst:.2} ms, skin {wrapped:.2} ms for {quads}"
        );
    }
}

#[test]
#[ignore = "benchmark"]
fn bench_water() {
    let poured = || {
        let mut bodies = RigidBodies::new(0.3, 1.7);
        bodies.add_wall(Vec3::Y * -0.5, vec3(5.0, 0.5, 5.0), 0.0);
        for side in [-0.6, 0.6] {
            bodies.add_wall(vec3(side, 0.5, 0.0), vec3(0.01, 0.5, 0.6), 0.0);
            bodies.add_wall(vec3(0.0, 0.5, side), vec3(0.6, 0.5, 0.01), 0.0);
        }
        let water = bodies.add_water(&WaterDesc {
            most: 4000,
            ..WaterDesc::default()
        });
        bodies.fill(water, vec3(-0.55, 0.0, -0.55), vec3(0.2, 3.0, 0.55));
        bodies
    };
    thrust_counting::bench_fresh("physics/10 frames of 4000 drops", poured, |bodies| {
        run(bodies, 1.0 / 6.0);
    });
}
