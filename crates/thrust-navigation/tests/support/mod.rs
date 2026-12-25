#![allow(dead_code)]

use thrust_core::Random;
use thrust_core::math::{Vec3, vec3};
use thrust_navigation::{GROUND, ItemId, Mesh, Scenery, Shape};

pub const REACH: Vec3 = Vec3::splat(1.5);

pub fn solid(low: Vec3, high: Vec3) -> (Vec<Vec3>, Vec<[u32; 3]>) {
    let corner = |index: usize| {
        let pick = |bit: usize, axis: usize| {
            if index >> bit & 1 == 1 {
                high[axis]
            } else {
                low[axis]
            }
        };
        vec3(pick(0, 0), pick(1, 1), pick(2, 2))
    };
    let sides = [
        [2, 6, 7, 3],
        [0, 1, 5, 4],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
        [0, 2, 3, 1],
        [4, 5, 7, 6],
    ];
    let triangles = sides.iter().flat_map(|[a, b, c, d]| [[*a, *b, *c], [*a, *c, *d]]);
    ((0..8).map(corner).collect(), triangles.collect())
}

pub fn put(scenery: &mut Scenery, low: Vec3, high: Vec3) -> ItemId {
    let (points, triangles) = solid(low, high);
    scenery.add(&points, &triangles, GROUND)
}

pub fn floor(scenery: &mut Scenery, low: [f32; 2], high: [f32; 2]) -> ItemId {
    put(scenery, vec3(low[0], -0.2, low[1]), vec3(high[0], 0.0, high[1]))
}

pub fn built(scenery: &mut Scenery) -> Mesh {
    let mut mesh = Mesh::new(*scenery.shape(), 4096).unwrap();
    mesh.build(scenery).unwrap();
    mesh
}

pub fn maze(shape: Shape, side: usize, room: f32, seed: u64) -> Scenery {
    let mut random = Random::new(seed);
    let mut open = vec![[false; 2]; side * side];
    let mut known = vec![false; side * side];
    let mut trail = vec![0usize];
    known[0] = true;
    while let Some(here) = trail.last().copied() {
        let (x, z) = (here % side, here / side);
        let mut ways = Vec::new();
        if x + 1 < side && !known[here + 1] {
            ways.push((here + 1, here, 0));
        }
        if x > 0 && !known[here - 1] {
            ways.push((here - 1, here - 1, 0));
        }
        if z + 1 < side && !known[here + side] {
            ways.push((here + side, here, 1));
        }
        if z > 0 && !known[here - side] {
            ways.push((here - side, here - side, 1));
        }
        if ways.is_empty() {
            trail.pop();
            continue;
        }
        let (next, wall, axis) = ways[random.index(ways.len())];
        open[wall][axis] = true;
        known[next] = true;
        trail.push(next);
    }
    for _ in 0..side * side / 5 {
        let axis = random.index(2);
        open[random.index(side * side)][axis] = true;
    }
    let mut scenery = Scenery::new(shape);
    let size = side as f32 * room;
    floor(&mut scenery, [0.0, 0.0], [size, size]);
    let half = 0.15;
    let wall = |scenery: &mut Scenery, low: [f32; 2], high: [f32; 2]| {
        let (low, high) = (vec3(low[0], 0.0, low[1]), vec3(high[0], 2.5, high[1]));
        put(scenery, low - vec3(half, 0.0, half), high + vec3(half, 0.0, half));
    };
    wall(&mut scenery, [0.0, 0.0], [size, 0.0]);
    wall(&mut scenery, [0.0, 0.0], [0.0, size]);
    for z in 0..side {
        for x in 0..side {
            let (left, near) = (x as f32 * room, z as f32 * room);
            let edge = |axis: usize| [x, z][axis] + 1 == side || !open[z * side + x][axis];
            if edge(0) {
                wall(&mut scenery, [left + room, near], [left + room, near + room]);
            }
            if edge(1) {
                wall(&mut scenery, [left, near + room], [left + room, near + room]);
            }
        }
    }
    scenery
}
