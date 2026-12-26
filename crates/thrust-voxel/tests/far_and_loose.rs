use std::collections::HashMap;
use thrust_core::Random;
use thrust_core::math::{DVec3, Quat, Vec3, dvec3};
use thrust_physics::{BodyDesc, RigidBodies, Shape};
use thrust_voxel::{Brush, Built, Key, Look, Sample, Soil, SoilDesc};

const EARTH: u8 = 1;
const STONE: u8 = 2;

fn top(x: f64, z: f64) -> f64 {
    (x * 0.11).sin() * 2.0 + (z * 0.07).cos() * 3.0
}

fn hills(place: DVec3) -> Sample {
    let kind = if place.x < 1.3 { EARTH } else { STONE };
    let distance = (place.y - top(place.x, place.z)) as f32;
    Sample { distance, kind }
}

fn flat(place: DVec3) -> Sample {
    Sample {
        distance: place.y as f32,
        kind: STONE,
    }
}

fn thin_grass(place: DVec3) -> Sample {
    let distance = (place.y - top(place.x, place.z)) as f32;
    let kind = if distance > -0.5 { EARTH } else { STONE };
    Sample { distance, kind }
}

fn build_all(soil: &mut Soil, held: &mut HashMap<Key, Built>) {
    while let Some(task) = soil.next_task() {
        let built = task.build();
        assert!(soil.accept(&built));
        held.insert(built.key, built);
    }
    for key in soil.gone() {
        assert!(held.remove(&key).is_some());
    }
}

fn heights(held: &HashMap<Key, Built>, x: f64, z: f64) -> Vec<f64> {
    let mut found = Vec::new();
    for built in held.values() {
        let (px, pz) = ((x - built.corner.x) as f32, (z - built.corner.z) as f32);
        for (_, mesh) in &built.parts {
            for triangle in mesh.indices.as_chunks::<3>().0 {
                let [a, b, c] = triangle.map(|index| Vec3::from(mesh.vertices[index as usize].position));
                let side = |a: Vec3, b: Vec3| (b.x - a.x) * (pz - a.z) - (b.z - a.z) * (px - a.x);
                let parts = [side(b, c), side(c, a), side(a, b)];
                let sum: f32 = parts.iter().sum();
                if sum.abs() > 1e-9 && parts.iter().all(|part| part / sum >= -1e-4) {
                    let y = (a.y * parts[0] + b.y * parts[1] + c.y * parts[2]) / sum;
                    found.push(built.corner.y + f64::from(y));
                }
            }
        }
    }
    found
}

#[test]
fn far_ground_gets_coarser_without_holes() {
    let desc = SoilDesc {
        levels: 4,
        most_chunks: 4096,
        ..SoilDesc::default()
    };
    let mut soil = Soil::new(desc, hills);
    let mut held = HashMap::new();
    soil.follow(&[DVec3::ZERO], 16.0);
    let chunks = soil.waiting();
    build_all(&mut soil, &mut held);
    let triangles = |level: u8| -> usize {
        let own = held.values().filter(|built| built.key.level == level);
        own.flat_map(|built| &built.parts)
            .map(|(_, mesh)| mesh.indices.len() / 3)
            .sum()
    };
    let counts: Vec<usize> = (0..4).map(triangles).collect();
    println!("{chunks} chunks, triangles {counts:?}");
    assert!(counts.iter().all(|count| *count > 0));
    let one = 256.0 * 256.0 * 32.0;
    assert!((counts.iter().sum::<usize>() as f64) < one * 0.2);
    let mut random = Random::new(5);
    let mut most = 0.0_f64;
    for _ in 0..1500 {
        let x = f64::from(random.unit() * 220.0 - 110.0);
        let z = f64::from(random.unit() * 220.0 - 110.0);
        let near = heights(&held, x, z).into_iter().fold(f64::MIN, f64::max);
        let allowed = 0.05 + x.abs().max(z.abs()) * 0.012;
        most = most.max((near - top(x, z)).abs() / allowed);
        assert!((near - top(x, z)).abs() < allowed, "{x} {z} {near} {}", top(x, z));
    }
    println!("largest error {most} of what is allowed");
}

#[test]
fn coarse_ground_goes_when_the_fine_one_is_there() {
    let desc = SoilDesc {
        levels: 3,
        most_chunks: 4096,
        ..SoilDesc::default()
    };
    let mut soil = Soil::new(desc, flat);
    let mut held = HashMap::new();
    soil.follow(&[DVec3::ZERO], 12.0);
    build_all(&mut soil, &mut held);
    soil.follow(&[dvec3(20.0, 0.0, 0.0)], 12.0);
    let before: Vec<Key> = soil.gone().collect();
    let new = soil.waiting();
    assert!(new > 0);
    build_all(&mut soil, &mut held);
    println!("{} went at once, {new} new", before.len());
    let spot = heights(&held, 20.1, 0.1);
    assert!(!spot.is_empty() && spot.iter().all(|y| y.abs() < 0.3), "{spot:?}");
    soil.follow(&[dvec3(20.0, 0.0, 0.0)], 12.0);
    assert_eq!((soil.waiting(), soil.gone().count()), (0, 0));
}

#[test]
fn a_thin_layer_covers_far_ground_too() {
    for look in [Look::Separate, Look::Layered] {
        let desc = SoilDesc {
            levels: 4,
            look,
            most_chunks: 4096,
            ..SoilDesc::default()
        };
        let mut soil = Soil::new(desc, thin_grass);
        let mut held = HashMap::new();
        soil.follow(&[DVec3::ZERO], 16.0);
        build_all(&mut soil, &mut held);
        let far = held.values().filter(|built| built.key.level == 3);
        let (mut grass, mut bare) = (0, 0);
        for (kind, mesh) in far.flat_map(|built| &built.parts) {
            for vertex in &mesh.vertices {
                let is_grass = match look {
                    Look::Separate => *kind == EARTH,
                    Look::Layered => vertex.uv[0] as u32 >> 6 & 63 == 63,
                };
                *(if is_grass { &mut grass } else { &mut bare }) += 1;
            }
        }
        assert!(grass > 1000 && bare * 100 < grass, "{look:?} {grass} {bare}");
    }
}

#[test]
fn a_dig_shows_in_the_distance() {
    let desc = SoilDesc {
        levels: 3,
        most_chunks: 4096,
        ..SoilDesc::default()
    };
    let mut soil = Soil::new(desc, flat);
    let center = dvec3(40.0, 0.0, 0.0);
    soil.dig(&Brush::Ball { center, radius: 6.0 }, |_| true).unwrap();
    let mut held = HashMap::new();
    soil.follow(&[DVec3::ZERO], 12.0);
    build_all(&mut soil, &mut held);
    let deep = heights(&held, 40.1, 0.1).into_iter().fold(f64::MIN, f64::max);
    assert!((deep + 6.0).abs() < 0.5, "{deep}");
    soil.fill(&Brush::Ball { center, radius: 6.5 }, EARTH).unwrap();
    build_all(&mut soil, &mut held);
    let high = heights(&held, 40.1, 0.1).into_iter().fold(f64::MIN, f64::max);
    assert!((high - 6.5).abs() < 0.5, "{high}");
}

#[test]
fn kinds_blend_over_the_border() {
    let desc = SoilDesc {
        look: Look::Layered,
        ..SoilDesc::default()
    };
    let mut soil = Soil::new(desc, hills);
    let mut held = HashMap::new();
    soil.follow(&[DVec3::ZERO], 12.0);
    build_all(&mut soil, &mut held);
    let (mut mixed, mut pure) = (0, 0);
    for built in held.values().filter(|built| !built.parts.is_empty()) {
        assert_eq!((built.parts.len(), built.parts[0].0), (1, 0));
        for vertex in &built.parts[0].1.vertices {
            let word = vertex.uv[0] as u32;
            let shares = [word >> 6 & 63, word >> 12 & 63];
            assert!((62..=64).contains(&(shares[0] + shares[1])) && vertex.uv[1] == 0.0);
            let x = built.corner.x + f64::from(vertex.position[0]);
            if shares.contains(&0) {
                pure += 1;
            } else {
                mixed += 1;
                assert!((x - 1.3).abs() < 0.4, "{x}");
            }
        }
    }
    assert!(mixed > 50 && pure > mixed * 5, "{mixed} {pure}");
}

#[test]
fn what_is_cut_off_falls_as_a_body() {
    let mut soil = Soil::new(SoilDesc::default(), flat);
    let block = |x: f64, y: f64, half: Vec3| Brush::Block {
        center: dvec3(x, y, 0.0),
        half,
        turn: Quat::IDENTITY,
    };
    soil.fill(&block(0.0, 2.0, Vec3::new(0.5, 3.0, 0.5)), EARTH)
        .unwrap();
    soil.fill(&block(0.0, 5.9, Vec3::new(2.0, 1.1, 2.0)), EARTH)
        .unwrap();
    let notch = Brush::Ball {
        center: dvec3(0.5, 2.5, 0.0),
        radius: 0.4,
    };
    soil.dig(&notch, |_| true).unwrap();
    assert!(soil.loosen(&notch, 20_000).unwrap().is_empty());
    let through = block(0.0, 2.5, Vec3::new(1.0, 0.4, 1.0));
    soil.dig(&through, |_| true).unwrap();
    let few = soil.loosen(&through, 500).unwrap();
    assert!(
        few.is_empty(),
        "{:?}",
        few.iter()
            .map(|piece| (piece.center, piece.moved.clone()))
            .collect::<Vec<_>>()
    );
    let loose = soil.loosen(&through, 20_000).unwrap();
    assert_eq!(loose.len(), 1);
    let piece = &loose[0];
    let exact = 4.0 * 2.2 * 4.0 + 1.9;
    assert!(
        (piece.moved.total() / exact - 1.0).abs() < 0.06,
        "{:?} {exact}",
        piece.moved
    );
    assert!((piece.center.y - 5.8).abs() < 0.15, "{}", piece.center);
    assert!(!soil.is_solid(dvec3(0.0, 6.0, 0.0)) && soil.is_solid(dvec3(0.0, 1.0, 0.0)));
    assert!(soil.loosen(&through, 20_000).unwrap().is_empty());
    soil.follow(&[DVec3::ZERO], 9.0);
    let mut bodies = RigidBodies::new(0.3, 1.7);
    while let Some(task) = soil.next_task() {
        let built = task.build();
        assert!(soil.accept(&built));
        if let Some((points, triangles)) = built.solid() {
            bodies
                .add_solid(built.corner.as_vec3(), points, triangles)
                .unwrap();
        }
    }
    let desc = BodyDesc {
        rotation: Quat::IDENTITY,
        position: piece.center.as_vec3(),
        mass: 100.0,
        friction: 0.6,
        bounce: 0.0,
        drag: 0.2,
        buoyancy: 0.0,
    };
    let body = bodies.add(&Shape::hull(piece.points()).unwrap(), desc);
    bodies.release(body, Vec3::ZERO, Vec3::ZERO);
    (0..240).for_each(|_| bodies.advance(1.0 / 60.0, None, |_, _| {}));
    let position = bodies.place(body).translation;
    assert!(position.y < 3.0 && position.y > 0.5, "{position}");
}

#[test]
#[ignore = "timing"]
fn cost_of_far_ground_and_loose_pieces() {
    let mut soil = Soil::new(SoilDesc::default(), hills);
    let mut random = Random::new(3);
    let (mut sum, mut most) = (0.0_f32, 0.0_f32);
    for _ in 0..100 {
        let x = f64::from(random.unit() * 40.0);
        let brush = Brush::Ball {
            center: dvec3(x, top(x, 0.0), 0.0),
            radius: 1.5,
        };
        soil.dig(&brush, |_| true).unwrap();
        let start = std::time::Instant::now();
        soil.loosen(&brush, 30_000).unwrap();
        let time = start.elapsed().as_secs_f32() * 1e3;
        (sum, most) = (sum + time, most.max(time));
    }
    println!("loosen {:.3} ms, at most {most:.3} ms", sum / 100.0);
    let desc = SoilDesc {
        levels: 5,
        most_chunks: 8192,
        ..SoilDesc::default()
    };
    let mut soil = Soil::new(desc, hills);
    let start = std::time::Instant::now();
    soil.follow(&[DVec3::ZERO], 24.0);
    println!(
        "follow {:.3} ms, {} chunks",
        start.elapsed().as_secs_f32() * 1e3,
        soil.waiting()
    );
}
