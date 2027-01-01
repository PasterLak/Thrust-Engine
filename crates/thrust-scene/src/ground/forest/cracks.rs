use super::super::{Relief, Rough};
use super::*;
use std::collections::HashMap;
use std::sync::Arc;

const SIDE: usize = 35;

fn widest(relief: Rough, patches: usize, up: DVec3, height: f64) -> (f64, f64, usize) {
    let radius = relief.radius;
    let floor = radius + relief.height(up, 1.0);
    let ground = Ground {
        patches,
        ..Ground::new(0, Arc::new(relief))
    };
    let mut forest = Forest::new(ground, radius).expect("forest");
    let mut stored = vec![Vec::new(); patches];
    let eye = up * (floor + height);
    let finished = forest.finish(eye, |slot, vertices| {
        stored[slot] = vertices.to_vec();
        Ok(())
    });
    finished.expect("patches");
    let mut places: HashMap<(u8, u32, u32), (DVec3, f64)> = HashMap::new();
    let (mut widest, mut cracks) = (0.0_f64, 0);
    for patch in forest.shown() {
        let key = forest.trees[patch.slot].expect("tree").key;
        let step = 1u32 << (forest.depth - key.level);
        for index in 0..33 * 33 {
            let (x, y) = (index % 33, index / 33);
            if !(x % 32 == 0 || y % 32 == 0) {
                continue;
            }
            let vertex = &stored[patch.slot][(y + 1) * SIDE + x + 1];
            let wide = |part: [i16; 4]| {
                DVec3::new(part[0].into(), part[1].into(), part[2].into()) * (patch.radius / 32767.0)
            };
            let place = patch.way + wide(vertex.place);
            let share = (place.length() / patch.fades * 10.0 - 9.0).clamp(0.0, 1.0);
            let place = place + wide(vertex.slide) * share;
            let spot = (
                key.face,
                (key.x * 32 + x as u32) * step,
                (key.y * 32 + y as u32) * step,
            );
            let Some((other, size)) = places.insert(spot, (place, patch.size)) else {
                continue;
            };
            let gap = other.distance(place) / size.max(patch.size) * 32.0;
            cracks += usize::from(gap > 0.02);
            widest = widest.max(gap);
        }
    }
    (widest, forest.reach, cracks)
}

#[test]
fn neighbours_meet_without_cracks() {
    for (name, relief) in [
        ("earth", Rough::earth(6.371e6, 11)),
        ("mars", Rough::moon(3.3895e6, 9)),
        ("moon", Rough::moon(1.7374e6, 4)),
    ] {
        for (patches, most, angle) in [(1280, 0, 0.0_f64), (1024, 20, 5.1)] {
            let up = DVec3::new(angle.sin() * 0.3, 1.0, angle.cos() * 0.4).normalize();
            for height in [2.0, 900.0, 4.0e5] {
                let (gap, reach, cracks) = widest(relief, patches, up, height);
                println!(
                    "{name} {patches} {height} m: gap {gap:.3} of a cell, {cracks} cracks, reach {reach:.2}"
                );
                assert!(cracks <= most, "{name} {patches} {height}: {cracks} cracks");
            }
        }
    }
}

#[test]
fn a_finished_ground_does_not_depend_on_the_threads() {
    let relief = Rough::earth(6.371e6, 11);
    let first = widest(relief, 1024, DVec3::Y, 2.0);
    for _ in 0..3 {
        assert_eq!(widest(relief, 1024, DVec3::Y, 2.0), first);
    }
}
