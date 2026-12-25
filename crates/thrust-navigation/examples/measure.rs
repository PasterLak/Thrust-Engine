#![allow(clippy::unwrap_used)]

#[path = "../tests/support/mod.rs"]
mod support;

use std::hint::black_box;
use std::time::Instant;
use support::{REACH, floor, maze, put};
use thrust_core::Random;
use thrust_core::math::{Vec3, vec3};
use thrust_navigation::{
    Builder, Costs, Crowd, Field, GROUND, Gait, Mesh, Path, Scenery, Search, Shape, State,
};

const SIZE: f32 = 200.0;
const DELTA: f32 = 1.0 / 60.0;

fn town() -> Scenery {
    let mut scenery = Scenery::new(Shape::default());
    let side = 200usize;
    let step = SIZE / side as f32;
    let height = |x: f32, z: f32| (x * 0.05).sin() * (z * 0.04).cos() * 2.0;
    let points: Vec<Vec3> = (0..=side)
        .flat_map(|z| (0..=side).map(move |x| (x as f32 * step, z as f32 * step)))
        .map(|(x, z)| vec3(x, height(x, z), z))
        .collect();
    let row = side as u32 + 1;
    let triangles: Vec<[u32; 3]> = (0..side as u32)
        .flat_map(|z| (0..side as u32).map(move |x| z * row + x))
        .flat_map(|corner| {
            [
                [corner, corner + row, corner + 1],
                [corner + 1, corner + row, corner + row + 1],
            ]
        })
        .collect();
    scenery.add(&points, &triangles, GROUND);
    let mut random = Random::new(11);
    for _ in 0..150 {
        let (x, z) = (random.range(5.0, SIZE - 15.0), random.range(5.0, SIZE - 15.0));
        let base = height(x, z);
        let high = vec3(
            x + random.range(5.0, 11.0),
            base + 6.0,
            z + random.range(5.0, 11.0),
        );
        put(&mut scenery, vec3(x, base - 3.0, z), high);
    }
    for _ in 0..1500 {
        let (x, z) = (random.range(1.0, SIZE - 1.0), random.range(1.0, SIZE - 1.0));
        let base = height(x, z);
        let half = vec3(random.range(0.1, 0.6), 1.2, random.range(0.1, 0.6));
        put(&mut scenery, vec3(x, base, z) - half, vec3(x, base, z) + half);
    }
    scenery
}

fn middle(times: &mut [f64], share: f64) -> f64 {
    times.sort_unstable_by(f64::total_cmp);
    times[((times.len() - 1) as f64 * share) as usize]
}

fn build(name: &str, mut make: impl FnMut() -> Scenery) -> Mesh {
    let mut scenery = make();
    let triangles = scenery.triangle_count();
    let shape = *scenery.shape();
    let mut mesh = Mesh::new(shape, 4096).unwrap();
    let tiles = scenery.changes();
    let start = Instant::now();
    let done = mesh.build(&mut scenery);
    let whole = start.elapsed().as_secs_f64() * 1e3;
    done.unwrap();
    let mut again = make();
    let mut builder = Builder::new(shape);
    let mut other = Mesh::new(shape, 4096).unwrap();
    let mut times = Vec::new();
    while again.changes() > 0 {
        let start = Instant::now();
        let done = other.refresh(&mut again, &mut builder, 1);
        times.push(start.elapsed().as_secs_f64() * 1e3);
        done.unwrap();
    }
    println!(
        "{name}: {triangles} triangles, {tiles} tiles in {whole:.1} ms on many threads, one tile {:.3} ms (99 % {:.3}), {} rects, mesh {} KB, scenery {} KB",
        middle(&mut times, 0.5),
        middle(&mut times, 0.99),
        mesh.rects().count(),
        mesh.memory() / 1024,
        scenery.memory() / 1024,
    );
    mesh
}

fn ways(name: &str, mesh: &Mesh, size: f32, reach: f32) {
    let mut random = Random::new(5);
    let mut any = |around: Option<Vec3>| {
        loop {
            let place = match around {
                None => vec3(random.range(0.0, size), 0.0, random.range(0.0, size)),
                Some(place) => place + vec3(random.range(-reach, reach), 0.0, random.range(-reach, reach)),
            };
            if let Some(spot) = mesh.nearest(place, vec3(0.2, 5.0, 0.2)) {
                return spot;
            }
        }
    };
    let pairs: Vec<_> = (0..2000)
        .map(|_| {
            let from = any(None);
            (from, any(Some(from.place)))
        })
        .collect();
    let mut search = Search::new(16_384);
    let mut path = Path::new(256);
    let costs = Costs::default();
    let (mut found, mut length, mut visited) = (0, 0.0, 0);
    let mut times = Vec::new();
    for (from, to) in &pairs {
        let start = Instant::now();
        search.begin(mesh, *from, *to, &costs);
        search.step(mesh, usize::MAX);
        search.finish(mesh, &mut path);
        times.push(start.elapsed().as_secs_f64() * 1e6);
        found += usize::from(path.complete);
        length += path.length();
        visited += search.visited();
    }
    let mean = times.iter().sum::<f64>() / times.len() as f64;
    println!(
        "{name}: way of {:.0} m, {} nodes, mean {mean:.1} us, median {:.1}, 99 % {:.1}, {:.1} per ms, {found} of {} complete",
        length / pairs.len() as f32,
        visited / pairs.len(),
        middle(&mut times, 0.5),
        middle(&mut times, 0.99),
        1000.0 / mean,
        pairs.len(),
    );
    let one = |label: &str, run: &mut dyn FnMut(usize)| {
        let mut times: Vec<f64> = (0..9)
            .map(|_| {
                let start = Instant::now();
                (0..pairs.len()).for_each(&mut *run);
                start.elapsed().as_secs_f64() * 1e9 / pairs.len() as f64
            })
            .collect();
        println!("  {label} {:.0} ns", middle(&mut times, 0.5));
    };
    one("nearest", &mut |index| {
        black_box(mesh.nearest(pairs[index].0.place, REACH));
    });
    one("sight", &mut |index| {
        black_box(mesh.trace(&pairs[index].0, pairs[index].1.place, &costs));
    });
}

fn crowd(mesh: &Mesh, count: usize) {
    let mut random = Random::new(8);
    let mut any = || {
        loop {
            let place = vec3(random.range(40.0, 160.0), 0.0, random.range(40.0, 160.0));
            if let Some(spot) = mesh.nearest(place, vec3(0.2, 5.0, 0.2)) {
                return spot;
            }
        }
    };
    let mut crowd = Crowd::new(count, 8192);
    let ids: Vec<_> = (0..count)
        .filter_map(|_| crowd.add(any(), Gait::default()))
        .collect();
    ids.iter().for_each(|id| crowd.go(*id, any().place));
    let mut times = Vec::new();
    for step in 0..3600 {
        let start = Instant::now();
        crowd.step(mesh, &[], &[], DELTA);
        let time = start.elapsed().as_secs_f64() * 1e3;
        if step >= 600 {
            times.push(time);
        }
        crowd.glide(mesh, DELTA);
        for id in &ids {
            if !matches!(crowd.state(*id), State::Walking | State::Searching) {
                crowd.go(*id, any().place);
            }
        }
    }
    println!(
        "{count} walkers: step {:.3} ms (99 % {:.3}), {} KB",
        middle(&mut times, 0.5),
        middle(&mut times, 0.99),
        crowd.memory() / 1024
    );
}

fn main() {
    let mesh = build("town 200 x 200 m", town);
    let side = 40;
    let labyrinth = build("maze 72 x 72 m", || {
        let mut scenery = maze(Shape::default(), side, 1.8, 1);
        floor(&mut scenery, [-5.0, -5.0], [-1.0, -1.0]);
        scenery
    });
    ways("town, near", &mesh, SIZE, 20.0);
    ways("town, far", &mesh, SIZE, 150.0);
    ways("maze", &labyrinth, side as f32 * 1.8, 30.0);
    let mut field = Field::new(16_384);
    if let Some(goal) = mesh.nearest(vec3(100.0, 0.0, 100.0), REACH * 4.0) {
        let start = Instant::now();
        field.aim(&mesh, goal, &Costs::default());
        while !field.step(&mesh, usize::MAX) {}
        println!(
            "field over the town {:.2} ms, {} KB",
            start.elapsed().as_secs_f64() * 1e3,
            field.memory() / 1024
        );
    }
    for count in [100, 1000, 4000] {
        crowd(&mesh, count);
    }
}
