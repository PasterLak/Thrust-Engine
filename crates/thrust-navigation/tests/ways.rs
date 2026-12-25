#![allow(clippy::unwrap_used)]

mod support;

use std::collections::BTreeSet;
use support::{REACH, built, floor, maze, put};
use thrust_core::Random;
use thrust_core::math::{Vec2, Vec3, vec2, vec3};
use thrust_core::world::Shift;
use thrust_navigation::{Costs, Jump, Mesh, Path, Progress, Scenery, Search, Shape};

struct Map {
    side: usize,
    cell: f32,
    free: Vec<bool>,
}

impl Map {
    fn of(mesh: &Mesh, size: f32) -> Self {
        let cell = mesh.shape().cell;
        let side = (size / cell).round() as usize;
        let mut free = vec![false; side * side];
        for (_, rect) in mesh.rects().filter(|(_, rect)| rect.heights[0].abs() < 0.1) {
            for z in 0..side {
                for x in 0..side {
                    let middle = vec2(x as f32 + 0.5, z as f32 + 0.5) * cell;
                    free[z * side + x] |= middle.cmpgt(rect.low).all() && middle.cmplt(rect.high).all();
                }
            }
        }
        Self { side, cell, free }
    }

    fn open(&self, x: i64, z: i64) -> bool {
        let side = self.side as i64;
        x >= 0 && z >= 0 && x < side && z < side && self.free[(z * side + x) as usize]
    }

    fn corners(&self) -> Vec<Vec2> {
        let side = self.side as i64;
        let spots = (0..=side).flat_map(|z| (0..=side).map(move |x| (x, z)));
        let corner = |(x, z): &(i64, i64)| {
            let around = [(0, 0), (-1, 0), (0, -1), (-1, -1)];
            around.iter().filter(|(dx, dz)| self.open(x + dx, z + dz)).count() == 3
        };
        spots
            .filter(corner)
            .map(|(x, z)| vec2(x as f32, z as f32) * self.cell)
            .collect()
    }

    fn sees(&self, from: Vec2, to: Vec2) -> bool {
        let steps = (from.distance(to) / self.cell * 16.0).ceil().max(1.0) as usize;
        let near = 1e-3;
        (0..=steps).all(|step| {
            let spot = from.lerp(to, step as f32 / steps as f32) / self.cell;
            let touching = |at: f32| [(at - near).floor() as i64, (at + near).floor() as i64];
            let cells = touching(spot.x)
                .into_iter()
                .flat_map(|x| touching(spot.y).map(|z| (x, z)));
            cells.into_iter().any(|(x, z)| self.open(x, z))
        })
    }

    fn shortest(&self, corners: &[Vec2], from: Vec2, to: Vec2) -> f32 {
        let mut spots = corners.to_vec();
        spots.extend([from, to]);
        let (start, end) = (spots.len() - 2, spots.len() - 1);
        let mut far = vec![f32::INFINITY; spots.len()];
        let mut left: BTreeSet<usize> = (0..spots.len()).collect();
        far[start] = 0.0;
        while let Some(here) = left.iter().copied().min_by(|a, b| far[*a].total_cmp(&far[*b])) {
            left.remove(&here);
            if here == end || far[here].is_infinite() {
                break;
            }
            for next in &left {
                let length = far[here] + spots[here].distance(spots[*next]);
                if length < far[*next] && self.sees(spots[here], spots[*next]) {
                    far[*next] = length;
                }
            }
        }
        far[end]
    }
}

fn length(path: &Path) -> f32 {
    path.length()
}

#[test]
fn ways_through_mazes_are_nearly_the_shortest() {
    let (mut worst, mut sum, mut count) = (0.0f32, 0.0, 0);
    for seed in 1..=4 {
        let (side, room) = (8, 1.8);
        let mut scenery = maze(Shape::default(), side, room, seed);
        let mesh = built(&mut scenery);
        let size = side as f32 * room;
        let map = Map::of(&mesh, size);
        let corners = map.corners();
        let mut random = Random::new(seed);
        let mut search = Search::new(4096);
        let mut path = Path::new(256);
        for _ in 0..12 {
            let mut any = || {
                let cell = |random: &mut Random| (random.index(side) as f32 + 0.5) * room;
                vec3(cell(&mut random), 0.0, cell(&mut random))
            };
            let (from, to) = (any(), any());
            if from == to {
                continue;
            }
            assert!(search.path(&mesh, from, to, &Costs::default(), &mut path));
            assert!(path.complete);
            let best = map.shortest(&corners, vec2(from.x, from.z), vec2(to.x, to.z));
            let share = length(&path) / best;
            assert!(share > 0.999, "{} is shorter than {best}", length(&path));
            worst = worst.max(share);
            sum += share;
            count += 1;
        }
    }
    println!("mean {:.4} worst {worst:.4}", sum / count as f32);
    assert!(worst < 1.03 && sum / (count as f32) < 1.005);
}

#[test]
fn ground_keeps_the_radius_from_walls_and_reaches_everything_else() {
    let shape = Shape::default();
    let mut scenery = Scenery::new(shape);
    floor(&mut scenery, [0.0, 0.0], [20.0, 20.0]);
    let mut random = Random::new(3);
    let mut walls = Vec::new();
    for _ in 0..30 {
        let low = vec3(random.range(1.0, 18.0), 0.0, random.range(1.0, 18.0));
        let high = low + vec3(random.range(0.05, 1.5), 2.0, random.range(0.05, 1.5));
        put(&mut scenery, low, high);
        walls.push((vec2(low.x, low.z), vec2(high.x, high.z)));
    }
    let mesh = built(&mut scenery);
    for _ in 0..20_000 {
        let spot = vec2(random.range(0.6, 19.4), random.range(0.6, 19.4));
        let away = walls
            .iter()
            .map(|(low, high)| spot.clamp(*low, *high).distance(spot));
        let away = away.fold(f32::INFINITY, f32::min);
        let found = mesh
            .nearest(vec3(spot.x, 0.0, spot.y), vec3(1e-4, 0.3, 1e-4))
            .is_some();
        let slack = shape.cell;
        assert!(
            !found || away > shape.radius - slack,
            "{spot} is {away} from a wall"
        );
        assert!(
            found || away < shape.radius * 1.42 + 2.0 * slack,
            "{spot} is closed, {away} from a wall"
        );
    }
}

fn hall() -> Scenery {
    let mut scenery = Scenery::new(Shape::default());
    floor(&mut scenery, [0.0, 0.0], [20.0, 10.0]);
    put(&mut scenery, vec3(9.9, 0.0, -0.1), vec3(10.1, 2.5, 4.5));
    put(&mut scenery, vec3(9.9, 0.0, 5.5), vec3(10.1, 2.5, 10.1));
    scenery
}

#[test]
fn a_closed_door_ends_the_way_and_changes_only_near_tiles() {
    let mut scenery = hall();
    let mut mesh = built(&mut scenery);
    let mut builder = thrust_navigation::Builder::new(Shape::default());
    let mut search = Search::new(1024);
    let mut path = Path::new(64);
    let (from, to) = (vec3(2.0, 0.0, 5.0), vec3(18.0, 0.0, 5.0));
    let costs = Costs::default();
    assert!(search.path(&mesh, from, to, &costs, &mut path) && path.complete);
    assert!((length(&path) - 16.0).abs() < 0.01);
    let door = scenery.add_box(
        vec3(10.0, 1.0, 5.0),
        vec3(0.1, 1.0, 0.6),
        0.0,
        thrust_navigation::BLOCKED,
    );
    let changed = scenery.changes();
    assert!(changed <= 4, "{changed} tiles changed");
    assert_eq!(mesh.refresh(&mut scenery, &mut builder, 16).unwrap(), changed);
    assert!(search.path(&mesh, from, to, &costs, &mut path) && !path.complete);
    assert!(path.turns().last().unwrap().spot.place.x < 10.0);
    assert!(scenery.remove(door) && !scenery.remove(door));
    mesh.refresh(&mut scenery, &mut builder, 16).unwrap();
    assert!(search.path(&mesh, from, to, &costs, &mut path) && path.complete);
}

#[test]
fn a_search_over_many_steps_survives_a_change() {
    let mut scenery = maze(Shape::default(), 8, 1.8, 5);
    let mut mesh = built(&mut scenery);
    let mut search = Search::new(4096);
    let (mut whole, mut path) = (Path::new(256), Path::new(256));
    let (from, to) = (vec3(0.9, 0.0, 0.9), vec3(13.5, 0.0, 13.5));
    let costs = Costs::default();
    assert!(search.path(&mesh, from, to, &costs, &mut whole));
    let [from, to] = [from, to].map(|place| mesh.nearest(place, REACH).unwrap());
    search.begin(&mesh, from, to, &costs);
    let mut steps = 0;
    while search.step(&mesh, 10) == Progress::Running {
        assert!(!search.finish(&mesh, &mut path));
        steps += 1;
        if steps == 2 {
            let blocked = vec3(-30.0, 0.0, -30.0);
            floor(&mut scenery, [blocked.x, blocked.z], [-29.0, -29.0]);
            mesh.build(&mut scenery).unwrap();
        }
    }
    assert!(steps > 3 && search.finish(&mesh, &mut path));
    assert_eq!(path.turns().len(), whole.turns().len());
    assert_eq!(length(&path), length(&whole));
}

#[test]
fn stairs_ramps_and_floors_above_each_other() {
    let mut scenery = Scenery::new(Shape::default());
    floor(&mut scenery, [0.0, 0.0], [20.0, 12.0]);
    put(&mut scenery, vec3(8.0, 2.8, 0.0), vec3(20.0, 3.0, 6.0));
    for step in 0..15 {
        let low = 3.5 + step as f32 * 0.3;
        put(
            &mut scenery,
            vec3(low, 0.0, 1.0),
            vec3(8.0, (step + 1) as f32 * 0.2, 3.0),
        );
    }
    let mesh = built(&mut scenery);
    let mut search = Search::new(1024);
    let mut path = Path::new(64);
    let costs = Costs::default();
    assert!(search.path(
        &mesh,
        vec3(12.0, 0.0, 4.0),
        vec3(12.0, 3.0, 4.0),
        &costs,
        &mut path
    ));
    assert!(path.complete);
    assert!(path.length() > 15.0, "{}", path.length());
    let highest = path
        .turns()
        .iter()
        .map(|turn| turn.spot.place.y)
        .fold(0.0, f32::max);
    assert!((highest - 3.0).abs() < 0.1);
    let above = mesh.nearest(vec3(12.0, 3.1, 4.0), REACH).unwrap();
    assert!((above.place.y - 3.0).abs() < 0.05);
    let steep = |rise: f32| {
        let mut scenery = Scenery::new(Shape::default());
        let points = [
            vec3(0.0, 0.0, 0.0),
            vec3(0.0, 0.0, 4.0),
            vec3(6.0, rise, 4.0),
            vec3(6.0, rise, 0.0),
        ];
        scenery.add(&points, &[[0, 1, 2], [0, 2, 3]], thrust_navigation::GROUND);
        built(&mut scenery).tiles() > 0
    };
    assert!(steep(3.0) && !steep(8.0));
}

#[test]
fn costly_ground_is_avoided_and_closed_ground_is_never_entered() {
    let mut scenery = Scenery::new(Shape::default());
    floor(&mut scenery, [0.0, 0.0], [20.0, 20.0]);
    scenery.add_box(vec3(10.0, 0.0, 8.0), vec3(2.0, 1.0, 6.0), 0.0, 5);
    let mesh = built(&mut scenery);
    let mut search = Search::new(2048);
    let mut path = Path::new(64);
    let (from, to) = (vec3(4.0, 0.0, 10.0), vec3(16.0, 0.0, 10.0));
    let mut walk = |costs: &Costs| {
        assert!(search.path(&mesh, from, to, costs, &mut path) && path.complete);
        path.length()
    };
    assert!((walk(&Costs::default()) - 12.0).abs() < 0.01);
    let around = 2.0 * vec2(4.0, 4.0).length() + 4.0;
    assert!((walk(&Costs::default().with(5, Some(8.0))) - around).abs() < 0.3);
    assert!((walk(&Costs::default().with(5, None)) - around).abs() < 0.3);
    assert!((walk(&Costs::default().with(5, Some(1.1))) - 12.0).abs() < 0.1);
}

#[test]
fn jumps_cross_gaps_in_their_direction() {
    let mut scenery = Scenery::new(Shape::default());
    floor(&mut scenery, [0.0, 0.0], [10.0, 10.0]);
    floor(&mut scenery, [12.0, 0.0], [22.0, 10.0]);
    let jump = Jump {
        from: vec3(9.6, 0.0, 5.0),
        to: vec3(12.4, 0.0, 5.0),
        both_ways: false,
        cost: 4.0,
        kind: 7,
    };
    let id = scenery.add_jump(jump);
    let mut mesh = built(&mut scenery);
    let mut search = Search::new(1024);
    let mut path = Path::new(64);
    let costs = Costs::default();
    let (here, there) = (vec3(2.0, 0.0, 2.0), vec3(20.0, 0.0, 8.0));
    assert!(search.path(&mesh, here, there, &costs, &mut path) && path.complete);
    let leap = path.turns().iter().find_map(|turn| turn.leap).unwrap();
    assert_eq!((leap.kind, path.turns().len()), (7, 3));
    assert!(leap.to.place.distance(jump.to) < 0.05);
    assert!(search.path(&mesh, there, here, &costs, &mut path) && !path.complete);
    scenery.remove(id);
    scenery.add_jump(Jump {
        both_ways: true,
        ..jump
    });
    mesh.build(&mut scenery).unwrap();
    assert!(search.path(&mesh, there, here, &costs, &mut path) && path.complete);
}

#[test]
fn sliding_follows_walls_and_never_leaves_the_ground() {
    let mut scenery = maze(Shape::default(), 6, 1.8, 9);
    let mesh = built(&mut scenery);
    let costs = Costs::default();
    let mut random = Random::new(1);
    let mut spot = mesh.nearest(vec3(0.9, 0.0, 0.9), REACH).unwrap();
    for _ in 0..20_000 {
        let way = vec3(random.range(-1.0, 1.0), 0.0, random.range(-1.0, 1.0));
        spot = mesh.slide(&spot, spot.place + way, &costs);
        let rect = mesh.rect(spot.poly).unwrap();
        assert!(rect.closest(spot.place).distance(spot.place) < 1e-3);
        assert!(spot.place.y.abs() < 0.01);
    }
    let door = built(&mut hall());
    let start = door.nearest(vec3(8.0, 0.0, 2.0), REACH).unwrap();
    let end = door.slide(&start, vec3(12.0, 0.0, 4.0), &costs);
    assert!(end.place.x < 9.65 && (end.place.z - 4.0).abs() < 0.01, "{end:?}");
    let hit = door.trace(&start, vec3(12.0, 0.0, 2.0), &costs);
    assert!(!hit.free && hit.wall == Vec3::NEG_X);
}

#[test]
fn a_shifted_origin_keeps_mesh_search_and_path() {
    let shift = Shift(thrust_core::math::I64Vec3::new(3, 0, -40_000));
    let mut scenery = maze(Shape::default(), 8, 1.8, 2);
    let mut mesh = built(&mut scenery);
    let mut search = Search::new(4096);
    let (mut before, mut after) = (Path::new(256), Path::new(256));
    let (from, to) = (vec3(0.9, 0.0, 0.9), vec3(13.5, 0.0, 13.5));
    assert!(search.path(&mesh, from, to, &Costs::default(), &mut before));
    let spots = [from, to].map(|place| mesh.nearest(place, REACH).unwrap());
    let near = Shift(thrust_core::math::I64Vec3::new(1, 0, -1));
    search.begin(&mesh, spots[0], spots[1], &Costs::default());
    search.step(&mesh, 20);
    mesh.shift(near);
    scenery.shift(near);
    search.shift(near);
    before.shift(near);
    while search.step(&mesh, 20) == Progress::Running {}
    assert!(search.finish(&mesh, &mut after));
    assert_eq!(before.turns().len(), after.turns().len());
    for (a, b) in before.turns().iter().zip(after.turns()) {
        assert!(a.spot.place.distance(b.spot.place) < 2e-3);
    }
    mesh.shift(shift);
    scenery.shift(shift);
    floor(&mut scenery, [0.0, 0.0], [10.0, 10.0]);
    mesh.build(&mut scenery).unwrap();
    assert!(search.path(
        &mesh,
        vec3(1.0, 0.0, 1.0),
        vec3(9.0, 0.0, 1.0),
        &Costs::default(),
        &mut after
    ));
    assert!((after.length() - 8.0).abs() < 0.01);
}

#[test]
fn a_goal_that_cannot_be_reached_is_given_up_early() {
    let mut scenery = maze(Shape::default(), 40, 1.8, 3);
    put(&mut scenery, vec3(30.0, 2.0, 30.0), vec3(34.0, 5.0, 34.0));
    let mesh = built(&mut scenery);
    let mut search = Search::new(16_384);
    let mut path = Path::new(256);
    let (from, roof) = (vec3(27.9, 0.0, 27.9), vec3(32.0, 5.0, 32.0));
    assert!(search.path(&mesh, from, roof, &Costs::default(), &mut path));
    assert!(!path.complete && search.visited() < 1200, "{}", search.visited());
}
