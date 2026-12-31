#![allow(clippy::unwrap_used)]

mod support;

use support::{REACH, built, floor, put};
use thrust_core::Fnv;
use thrust_core::math::{I64Vec3, Vec2, Vec3, vec3};
use thrust_core::world::Shift;
use thrust_counting::allocations_here;
use thrust_navigation::{
    BLOCKED, Builder, Costs, Crowd, Field, Gait, Jump, Mesh, Obstacle, Scenery, Shape, State, WalkerId,
};

const DELTA: f32 = 1.0 / 60.0;

fn door(width: f32) -> Scenery {
    let mut scenery = Scenery::new(Shape::default());
    floor(&mut scenery, [0.0, 0.0], [40.0, 20.0]);
    let half = width * 0.5;
    put(&mut scenery, vec3(19.9, 0.0, -0.1), vec3(20.1, 2.5, 10.0 - half));
    put(&mut scenery, vec3(19.9, 0.0, 10.0 + half), vec3(20.1, 2.5, 20.1));
    scenery
}

fn block(crowd: &mut Crowd, mesh: &Mesh, corner: Vec3, columns: usize, count: usize) -> Vec<WalkerId> {
    (0..count)
        .map(|index| {
            let way = vec3((index / columns) as f32, 0.0, (index % columns) as f32) * 0.8;
            let spot = mesh.nearest(corner + way, REACH).unwrap();
            crowd.add(spot, Gait::default()).unwrap()
        })
        .collect()
}

fn deepest(crowd: &Crowd, ids: &[WalkerId]) -> f32 {
    let places: Vec<Vec3> = ids.iter().filter_map(|id| crowd.place(*id)).collect();
    let mut deepest = 0.0f32;
    for (index, a) in places.iter().enumerate() {
        for b in &places[..index] {
            deepest = deepest.max(0.6 - a.distance(*b));
        }
    }
    deepest
}

struct Run {
    seconds: f32,
    overlap: f32,
    turns: f32,
    sum: u64,
}

fn through(by_field: bool) -> Run {
    crowd_through(by_field, 200, 15)
}

fn crowd_through(by_field: bool, count: usize, columns: usize) -> Run {
    let mesh = built(&mut door(1.0));
    let mut crowd = Crowd::new(200, 2048);
    let ids = block(&mut crowd, &mesh, vec3(3.0, 0.0, 4.0), columns, count);
    let goal = mesh.nearest(vec3(32.0, 0.0, 10.0), REACH).unwrap();
    let mut fields = [Field::new(2048)];
    if by_field {
        fields[0].aim(&mesh, goal, &Costs::default());
        while !fields[0].step(&mesh, 100) {}
        ids.iter().for_each(|id| crowd.flow(*id, 0));
    } else {
        crowd.gather(&mesh, &ids, goal);
    }
    let mut run = Run {
        seconds: 0.0,
        overlap: 0.0,
        turns: 0.0,
        sum: 0,
    };
    let mut hash = Fnv::default();
    let mut before = vec![Vec2::ZERO; ids.len()];
    let (mut turned, mut moving) = (0.0, 0);
    for step in 0..60 * 300 {
        crowd.step(&mesh, &fields, &[], DELTA);
        crowd.glide(&mesh, DELTA);
        for (id, before) in ids.iter().zip(&mut before) {
            let wish = crowd.wish(*id);
            let wish = Vec2::new(wish.x, wish.z);
            let near = (crowd.place(*id).unwrap().x - 20.0).abs() < 3.0;
            if near && wish.length() > 0.3 && before.length() > 0.3 {
                turned += wish.angle_to(*before).abs();
                moving += 1;
            }
            *before = wish;
        }
        if step % 30 == 0 {
            run.overlap = run.overlap.max(deepest(&crowd, &ids));
            for id in &ids {
                let place = crowd.place(*id).unwrap();
                hash = hash
                    .write(&place.x.to_bits().to_le_bytes())
                    .write(&place.z.to_bits().to_le_bytes());
            }
            if ids.iter().all(|id| crowd.state(*id) == State::Arrived) {
                run.seconds = step as f32 * DELTA;
                break;
            }
        }
    }
    run.turns = turned / moving as f32 / DELTA;
    run.sum = hash.finish();
    let left = ids
        .iter()
        .filter(|id| crowd.place(**id).unwrap().x < 20.0)
        .count();
    println!(
        "door: {} s, overlap {}, turning {} rad/s, {left} left",
        run.seconds, run.overlap, run.turns
    );
    run
}

#[test]
fn two_hundred_walkers_pass_a_door_and_gather() {
    let run = through(false);
    assert!(run.seconds > 0.0 && run.seconds < 280.0);
    assert!(run.overlap < 0.2);
    assert!(run.turns < 2.2);
    assert_eq!(run.sum, through(false).sum);
}

#[test]
fn nobody_stays_wedged_between_settled_walkers() {
    std::thread::scope(|scope| {
        for (count, columns) in [(116, 12), (123, 14), (154, 15), (193, 14)] {
            scope.spawn(move || {
                let run = crowd_through(false, count, columns);
                assert!(run.seconds > 0.0, "{count} walkers never settled");
            });
        }
    });
}

#[test]
fn a_horde_follows_a_field_through_a_door() {
    let run = through(true);
    assert!(run.seconds > 0.0 && run.seconds < 280.0);
    assert!(run.overlap < 0.2);
}

#[test]
fn two_groups_pass_each_other_in_a_corridor() {
    let mesh = built(&mut door(4.0));
    let mut crowd = Crowd::new(60, 1024);
    let left = block(&mut crowd, &mesh, vec3(4.0, 0.0, 6.0), 10, 30);
    let right = block(&mut crowd, &mesh, vec3(33.0, 0.0, 6.0), 10, 30);
    let spot = |x: f32| mesh.nearest(vec3(x, 0.0, 10.0), REACH).unwrap();
    crowd.gather(&mesh, &left, spot(34.0));
    crowd.gather(&mesh, &right, spot(6.0));
    let all = || left.iter().chain(&right);
    let mut seconds = 0.0;
    while seconds < 120.0 && !all().all(|id| crowd.state(*id) == State::Arrived) {
        crowd.step(&mesh, &[], &[], DELTA);
        crowd.glide(&mesh, DELTA);
        seconds += DELTA;
    }
    println!("corridor: {seconds} s");
    assert!(seconds < 90.0);
}

#[test]
fn walkers_avoid_a_moving_obstacle_and_settled_ones_stay() {
    let mesh = built(&mut door(4.0));
    let mut crowd = Crowd::new(2, 512);
    let ids = block(&mut crowd, &mesh, vec3(3.0, 0.0, 10.0), 1, 1);
    let still = crowd
        .add(
            mesh.nearest(vec3(8.0, 0.0, 10.0), REACH).unwrap(),
            Gait::default(),
        )
        .unwrap();
    crowd.go(ids[0], vec3(16.0, 0.0, 10.0));
    let mut cart = Obstacle {
        place: vec3(12.0, 0.0, 4.0),
        velocity: vec3(0.0, 0.0, 1.0),
        radius: 0.8,
    };
    let (mut nearest, mut closest) = (f32::INFINITY, f32::INFINITY);
    for _ in 0..60 * 30 {
        crowd.step(&mesh, &[], &[cart], DELTA);
        crowd.glide(&mesh, DELTA);
        cart.place += cart.velocity * DELTA;
        let place = crowd.place(ids[0]).unwrap();
        nearest = nearest.min(place.distance(cart.place));
        closest = closest.min(place.distance(crowd.place(still).unwrap()));
    }
    assert_eq!(crowd.state(ids[0]), State::Arrived);
    assert_eq!(crowd.place(still).unwrap().x, 8.0);
    assert!(nearest > 1.05 && closest > 0.58, "{nearest} {closest}");
}

#[test]
fn a_walker_turns_back_when_the_door_closes_and_jumps_a_gap() {
    let mut scenery = door(1.0);
    scenery.add_box(vec3(20.0, 0.0, 2.0), vec3(1.0, 3.0, 1.0), 0.0, BLOCKED);
    scenery.add_jump(Jump {
        from: vec3(19.0, 0.0, 18.0),
        to: vec3(21.0, 0.0, 18.0),
        both_ways: true,
        cost: 20.0,
        kind: 1,
    });
    let mut mesh = built(&mut scenery);
    let mut builder = Builder::new(*mesh.shape());
    let mut crowd = Crowd::new(1, 1024);
    let id = block(&mut crowd, &mesh, vec3(8.0, 0.0, 10.0), 1, 1)[0];
    crowd.go(id, vec3(30.0, 0.0, 10.0));
    let mut jumped = false;
    for step in 0..60 * 40 {
        if step == 300 {
            scenery.add_box(vec3(20.0, 1.0, 10.0), vec3(0.1, 1.0, 0.6), 0.0, BLOCKED);
            mesh.refresh(&mut scenery, &mut builder, 9).unwrap();
        }
        crowd.step(&mesh, &[], &[], DELTA);
        crowd.glide(&mesh, DELTA);
        jumped |= matches!(crowd.state(id), State::Jumping { kind: 1, .. });
    }
    assert!(jumped);
    assert_eq!(crowd.state(id), State::Arrived);
}

#[test]
fn a_shift_changes_nothing_and_a_steady_step_allocates_nothing() {
    let run = |shifted: bool| {
        let mesh = &mut built(&mut door(2.0));
        let mut crowd = Crowd::new(80, 1024);
        let ids = block(&mut crowd, mesh, vec3(3.0, 0.0, 4.0), 10, 80);
        let goal = mesh.nearest(vec3(32.0, 0.0, 10.0), REACH).unwrap();
        crowd.gather(mesh, &ids, goal);
        let shift = Shift(I64Vec3::new(-1, 0, 1));
        let mut before = 0;
        for step in 0..1500 {
            if step == 400 {
                before = allocations_here();
            }
            if shifted && step == 700 {
                mesh.shift(shift);
                crowd.shift(shift);
            }
            crowd.step(mesh, &[], &[], DELTA);
            crowd.glide(mesh, DELTA);
        }
        let new = allocations_here() - before;
        assert_eq!(new, 0);
        let back = if shifted { shift.meters() } else { Vec3::ZERO };
        let places = ids.iter().map(|id| crowd.place(*id).unwrap() + back);
        places.fold(Vec3::ZERO, |sum, place| sum + place) / ids.len() as f32
    };
    let (plain, shifted) = (run(false), run(true));
    println!("after: {plain} {shifted}");
    assert!(plain.distance(shifted) < 0.3, "{plain} {shifted}");
}

#[test]
#[ignore = "benchmark"]
fn bench_a_crowd() {
    let mesh = built(&mut door(2.0));
    let gathered = || {
        let mut crowd = Crowd::new(80, 1024);
        let ids = block(&mut crowd, &mesh, vec3(3.0, 0.0, 4.0), 10, 80);
        let goal = mesh.nearest(vec3(32.0, 0.0, 10.0), REACH).unwrap();
        crowd.gather(&mesh, &ids, goal);
        crowd
    };
    thrust_counting::bench_fresh("navigation/300 steps of 80 walkers", gathered, |crowd| {
        for _ in 0..300 {
            crowd.step(&mesh, &[], &[], DELTA);
            crowd.glide(&mesh, DELTA);
        }
    });
}
