use std::collections::HashMap;
use std::f32::consts::PI;
use thrust_asset::decode_normal;
use thrust_core::Random;
use thrust_core::math::{DVec3, IVec3, Quat, Vec3, dvec3, vec3};
use thrust_physics::{BodyDesc, RigidBodies, Shape};
use thrust_voxel::{Brush, Built, Ground, Look, Sample, Soil, SoilDesc};

const EARTH: u8 = 1;
const STONE: u8 = 2;

fn sky(_: DVec3) -> Sample {
    Sample {
        distance: 9.0,
        kind: 0,
    }
}

fn hills(place: DVec3) -> Sample {
    let top = (place.x * 0.21).sin() + (place.z * 0.17).cos() * 1.5;
    let distance = (place.y - top) as f32;
    let kind = if distance < -1.5 { STONE } else { EARTH };
    Sample { distance, kind }
}

fn build_all(soil: &mut Soil) -> Vec<Built> {
    let mut all = Vec::new();
    while let Some(task) = soil.next_task() {
        let built = task.build();
        assert!(soil.accept(&built));
        all.push(built);
    }
    assert_eq!(soil.waiting(), 0);
    all
}

fn corners(built: &[Built]) -> Vec<[(DVec3, Vec3); 3]> {
    let mut all = Vec::new();
    for chunk in built {
        for (_, mesh) in &chunk.parts {
            let (triangles, _) = mesh.indices.as_chunks::<3>();
            all.extend(triangles.iter().map(|triangle| {
                triangle.map(|index| {
                    let vertex = mesh.vertices[index as usize];
                    let place = chunk.corner + Vec3::from(vertex.position).as_dvec3();
                    (place, Vec3::from(decode_normal(vertex.normal)))
                })
            }));
        }
    }
    all
}

fn volume(triangles: &[[(DVec3, Vec3); 3]], middle: DVec3) -> f64 {
    let part = |triangle: &[(DVec3, Vec3); 3]| {
        let [a, b, c] = triangle.map(|(place, _)| place - middle);
        a.dot(b.cross(c)) / 6.0
    };
    triangles.iter().map(part).sum()
}

fn is_closed(triangles: &[[(DVec3, Vec3); 3]]) -> bool {
    let mut edges = HashMap::<[IVec3; 2], i32>::new();
    let key = |place: DVec3| (place * 2000.0 + 0.137).round().as_ivec3();
    for triangle in triangles {
        for side in 0..3 {
            let (a, b) = (key(triangle[side].0), key(triangle[(side + 1) % 3].0));
            if a != b {
                *edges.entry([a, b]).or_default() += 1;
                *edges.entry([b, a]).or_default() -= 1;
            }
        }
    }
    edges.values().all(|sum| *sum == 0)
}

#[test]
fn a_filled_ball_is_closed_round_and_has_its_volume() {
    let desc = SoilDesc {
        size: 0.125,
        ..SoilDesc::default()
    };
    let mut soil = Soil::new(desc, sky);
    let center = dvec3(1.0e6 + 0.3, -4.1, 0.2);
    let moved = soil.fill(&Brush::Ball { center, radius: 2.0 }, EARTH).unwrap();
    let exact = 4.0 / 3.0 * PI * 8.0;
    assert!((moved.total() / exact - 1.0).abs() < 0.01, "{moved:?}");
    soil.follow(&[center], 4.0);
    let built = build_all(&mut soil);
    assert!(built.iter().filter(|chunk| !chunk.parts.is_empty()).count() >= 4);
    let triangles = corners(&built);
    assert!(is_closed(&triangles));
    let sum = volume(&triangles, center);
    assert!((sum as f32 / exact - 1.0).abs() < 0.02, "{sum} {exact}");
    for (place, normal) in triangles.as_flattened() {
        let out = (*place - center).as_vec3();
        assert!((out.length() - 2.0).abs() < 0.02, "{out}");
        assert!(normal.dot(out.normalize()) > 0.98, "{normal} {out}");
    }
}

#[test]
fn digging_gives_what_was_there_and_leaves_no_gaps() {
    let mut soil = Soil::new(SoilDesc::default(), hills);
    let center = dvec3(0.0, 0.0, 0.0);
    soil.follow(&[center], 20.0);
    let before = build_all(&mut soil).len();
    let brush = Brush::Capsule {
        ends: [dvec3(-9.0, -5.0, 1.0), dvec3(9.0, -5.0, -2.0)],
        radius: 1.2,
    };
    let moved = soil.dig(&brush, |_| true).unwrap();
    let long = 18.0_f32.hypot(3.0);
    let exact = PI * 1.44 * (long + 1.6);
    assert!((moved.total() / exact - 1.0).abs() < 0.02, "{moved:?} {exact}");
    assert_eq!(moved.volumes.len(), 1);
    assert_eq!(moved.volumes[0].0, STONE);
    let changed = build_all(&mut soil);
    assert!(changed.len() < before / 4, "{} {before}", changed.len());
    let tunnel: Vec<_> = corners(&changed)
        .into_iter()
        .filter(|triangle| triangle.iter().all(|(place, _)| brush.distance(*place) < 0.1))
        .collect();
    assert!(is_closed(&tunnel));
    let inside = -volume(&tunnel, dvec3(0.0, -5.0, 0.0)) as f32;
    assert!((inside / exact - 1.0).abs() < 0.03, "{inside} {exact}");
    assert_eq!(soil.dig(&brush, |_| true).unwrap().total(), 0.0);
    let hard = Brush::Ball {
        center: dvec3(3.0, -9.0, 3.0),
        radius: 1.0,
    };
    assert_eq!(soil.dig(&hard, |kind| kind != STONE).unwrap().total(), 0.0);
}

#[test]
fn a_ray_finds_the_ground_and_the_hole_in_it() {
    let mut soil = Soil::new(SoilDesc::default(), hills);
    let from = dvec3(2.0, 9.0, -3.0);
    let top = f64::from(hills(dvec3(2.0, 0.0, -3.0)).distance);
    let struck = soil.strike(from, Vec3::NEG_Y, 30.0).unwrap();
    assert!((struck.place.y + top).abs() < 0.03, "{struck:?} {top}");
    assert!(struck.normal.y > 0.9 && struck.kind == EARTH);
    let hole = Brush::Ball {
        center: struck.place,
        radius: 2.5,
    };
    soil.dig(&hole, |_| true).unwrap();
    let deeper = soil.strike(from, Vec3::NEG_Y, 30.0).unwrap();
    assert!(
        (deeper.distance - struck.distance - 2.5).abs() < 0.04,
        "{deeper:?}"
    );
    assert_eq!(deeper.kind, STONE);
    assert_eq!(soil.strike(from, Vec3::Y, 30.0), None);
    assert!(!soil.is_solid(struck.place));
}

#[test]
fn a_save_holds_only_changes_and_damage_is_noticed() {
    let mut soil = Soil::new(SoilDesc::default(), hills);
    let mut random = Random::new(3);
    for _ in 0..20 {
        let center = dvec3(1.0, 0.0, 1.0) * f64::from(random.unit() * 12.0);
        let radius = 0.5 + random.unit();
        soil.dig(&Brush::Ball { center, radius }, |_| true).unwrap();
        let center = center + dvec3(3.0, 1.0, 0.0);
        let turn = Quat::from_rotation_y(random.unit());
        let half = Vec3::splat(radius);
        soil.fill(&Brush::Block { center, half, turn }, 7).unwrap();
    }
    let bytes = soil.save();
    assert!(bytes.len() < soil.changed_chunks() * 24_000, "{}", bytes.len());
    let mut other = Soil::new(SoilDesc::default(), hills);
    other.load(&bytes).unwrap();
    assert_eq!(other.save(), bytes);
    for _ in 0..500 {
        let place = dvec3(1.0, 0.0, 1.0) * f64::from(random.unit() * 14.0);
        assert_eq!(soil.is_solid(place), other.is_solid(place));
    }
    for length in [0, 3, 11, 12, 40, bytes.len() / 2, bytes.len() - 1] {
        assert!(other.load(&bytes[..length]).is_err());
    }
    thrust_counting::harm(&bytes, 300, 1 << 26, |bytes| {
        let _ = other.load(bytes);
    });
    let few = SoilDesc {
        most_changed: 1,
        ..SoilDesc::default()
    };
    let mut few = Soil::new(few, hills);
    assert!(few.load(&bytes).is_err());
    let wide = Brush::Ball {
        center: DVec3::ZERO,
        radius: 9.0,
    };
    assert!(few.dig(&wide, |_| true).is_err());
    assert_eq!(few.changed_chunks(), 0);
}

#[test]
fn chunks_are_forgotten_behind_a_traveller() {
    let desc = SoilDesc {
        most_chunks: 200,
        ..SoilDesc::default()
    };
    let mut soil = Soil::new(desc, hills);
    let mut held = std::collections::HashSet::new();
    for step in 0..40 {
        soil.follow(&[dvec3(f64::from(step) * 5.0, 0.0, 0.0)], 16.0);
        for key in soil.gone().collect::<Vec<_>>() {
            held.remove(&key);
        }
        held.extend(build_all(&mut soil).iter().map(|chunk| chunk.key));
        assert!(held.len() <= 200);
    }
    assert!(held.iter().all(|key| key.at.x > 15), "{held:?}");
    let task = {
        soil.follow(&[DVec3::ZERO], 16.0);
        soil.next_task().unwrap()
    };
    soil.follow(&[dvec3(900.0, 0.0, 0.0)], 16.0);
    assert!(!soil.accept(&task.build()));
}

#[test]
fn a_ball_falls_into_a_hole_dug_under_it() {
    let flat = |place: DVec3| Sample {
        distance: place.y as f32,
        kind: EARTH,
    };
    let mut soil = Soil::new(SoilDesc::default(), flat);
    let mut bodies = RigidBodies::new(0.3, 1.7);
    let desc = BodyDesc {
        rotation: Quat::IDENTITY,
        position: vec3(1.0, 0.45, 1.0),
        mass: 5.0,
        friction: 0.6,
        bounce: 0.0,
        drag: 0.2,
        buoyancy: 0.0,
    };
    let ball = bodies.add(&Shape::ball(Vec3::ZERO, 0.4), desc);
    bodies.release(ball, Vec3::ZERO, Vec3::ZERO);
    let mut solids = HashMap::new();
    let mut heights = Vec::new();
    for round in 0..2 {
        if round == 1 {
            let center = dvec3(1.0, 0.0, 1.0);
            soil.dig(&Brush::Ball { center, radius: 2.0 }, |_| true).unwrap();
        }
        soil.follow(&[DVec3::ZERO], 6.0);
        for built in build_all(&mut soil) {
            if let Some(old) = solids.remove(&built.key) {
                bodies.remove_solid(old);
            }
            if let Some((points, triangles)) = built.solid() {
                let solid = bodies.add_solid(built.corner.as_vec3(), points, triangles);
                solids.insert(built.key, solid.unwrap());
            }
        }
        for _ in 0..360 {
            bodies.advance(1.0 / 60.0, None, |_, _| {});
        }
        heights.push(bodies.place(ball).translation.y);
    }
    assert!((heights[0] - 0.4).abs() < 0.03, "{heights:?}");
    assert!((heights[1] + 1.6).abs() < 0.05, "{heights:?}");
}

#[test]
#[ignore = "measures"]
fn cost() {
    let mut soil = Soil::new(SoilDesc::default(), hills);
    soil.follow(&[DVec3::ZERO], 48.0);
    let start = std::time::Instant::now();
    let built = build_all(&mut soil);
    let each = start.elapsed().as_secs_f64() * 1e3;
    let full = built.iter().filter(|chunk| !chunk.parts.is_empty()).count();
    let triangles = corners(&built).len();
    println!(
        "{} chunks, {full} with a surface, {triangles} triangles: {each:.1} ms",
        built.len()
    );
    let (mut dig, mut mesh, mut count) = (0.0, 0.0, 0);
    for step in 0..50 {
        let center = dvec3(f64::from(step) - 25.0, 0.0, 3.0);
        let start = std::time::Instant::now();
        soil.dig(&Brush::Ball { center, radius: 1.5 }, |_| true).unwrap();
        dig += start.elapsed().as_secs_f64() * 1e3;
        let start = std::time::Instant::now();
        count += build_all(&mut soil).len();
        mesh += start.elapsed().as_secs_f64() * 1e3;
    }
    println!(
        "a dig {:.2} ms, a rebuilt chunk {:.2} ms, {} chunks a dig",
        dig / 50.0,
        mesh / f64::from(count as u32),
        count / 50
    );
}

struct Careful;

impl Ground for Careful {
    fn sample(&self, place: DVec3) -> Sample {
        hills(place)
    }

    fn steepness(&self) -> f32 {
        f32::INFINITY
    }
}

#[test]
fn far_ground_is_left_out_without_a_trace() {
    for look in [Look::Separate, Look::Layered] {
        let desc = SoilDesc {
            levels: 3,
            look,
            ..SoilDesc::default()
        };
        let [mut quick, mut careful] = [Soil::new(desc, hills), Soil::new(desc, Careful)];
        for step in 0..4 {
            let center = dvec3(f64::from(step) * 5.0, 0.0, 3.0);
            let built = [&mut quick, &mut careful].map(|soil| {
                soil.follow(&[center], 12.0);
                soil.dig(&Brush::Ball { center, radius: 1.5 }, |_| true).unwrap();
                build_all(soil)
            });
            let [quick, careful] = &built;
            assert_eq!(quick.len(), careful.len());
            for (quick, careful) in quick.iter().zip(careful) {
                assert_eq!(quick.key, careful.key);
                assert_eq!(quick.parts.len(), careful.parts.len());
                for ((kind, one), (other, two)) in quick.parts.iter().zip(&careful.parts) {
                    assert_eq!((kind, &one.indices), (other, &two.indices));
                    let bytes = |mesh: &thrust_asset::Mesh| {
                        thrust_core::bytemuck::cast_slice::<_, u8>(&mesh.vertices).to_vec()
                    };
                    assert!(bytes(one) == bytes(two));
                }
            }
        }
    }
}

#[test]
#[ignore = "benchmark"]
fn bench_digging() {
    let ground = || {
        let mut soil = Soil::new(SoilDesc::default(), hills);
        soil.follow(&[DVec3::ZERO], 24.0);
        soil
    };
    thrust_counting::bench_fresh("voxel/build the ground around a player", ground, |soil| {
        build_all(soil);
    });
    let built = || {
        let mut soil = ground();
        build_all(&mut soil);
        soil
    };
    thrust_counting::bench_fresh("voxel/10 digs with new meshes", built, |soil| {
        for step in 0..10 {
            let center = dvec3(f64::from(step) - 5.0, 0.0, 3.0);
            soil.dig(&Brush::Ball { center, radius: 1.5 }, |_| true).unwrap();
            build_all(soil);
        }
    });
}
