use std::time::Instant;
use thrust_core::math::{Quat, Vec3, vec3};
use thrust_physics::{BodyDesc, Controls, RigidBodies, Shape, Surroundings, Terrain, VehicleDesc, WheelDesc};

const RATE: f32 = 72.0;
const SPOTS: usize = 36;

struct Run {
    name: &'static str,
    bodies: usize,
    awake: bool,
    hands: bool,
    warm: usize,
    frames: usize,
}

fn cylinder(radius: f32, height: f32) -> Option<Shape> {
    let points = (0..48).map(move |index| {
        let (sin, cos) = ((index / 2) as f32 / 24.0 * std::f32::consts::TAU).sin_cos();
        let y = if index % 2 == 0 { -height } else { height } * 0.5;
        vec3(radius * cos, y, radius * sin)
    });
    Shape::hull(points)
}

fn cube(side: f32) -> Option<Shape> {
    let corners = (0..8)
        .map(move |index| Vec3::from_array([0, 1, 2].map(|bit| ((index >> bit & 1) as f32 - 0.5) * side)));
    Shape::hull(corners)
}

fn world(run: &Run) -> RigidBodies {
    let mut world = RigidBodies::new(0.2, 1.7);
    world.surround(Surroundings {
        water: None,
        fastest: 15.0,
    });
    world.add_wall(vec3(0.0, -0.5, 0.0), vec3(20.0, 0.5, 20.0), 0.0);
    for (x, z, along) in [
        (-1.2, 0.0, false),
        (1.2, 0.0, false),
        (0.0, -1.2, true),
        (0.0, 1.2, true),
    ] {
        let half = if along {
            vec3(1.3, 0.5, 0.1)
        } else {
            vec3(0.1, 0.5, 1.3)
        };
        world.add_wall(vec3(x, 0.5, z), half, 0.0);
    }
    let ball = Some(Shape::ball(Vec3::ZERO, 0.06));
    let shapes: Vec<_> = [ball, cube(0.1), cylinder(0.04, 0.12)]
        .into_iter()
        .flatten()
        .collect();
    for index in 0..run.bodies {
        let level = index / 36;
        let spread = if run.awake { 0.2 } else { 0.3 };
        let place = vec3(
            (index % 6) as f32 * spread - 0.5,
            0.061 + level as f32 * 0.2,
            (index / 6 % 6) as f32 * spread - 0.5,
        );
        let body = world.add(
            &shapes[index % shapes.len()],
            BodyDesc {
                rotation: Quat::IDENTITY,
                position: place,
                mass: 0.4,
                friction: 0.7,
                bounce: 0.2,
                drag: 0.25,
                buoyancy: 0.0,
            },
        );
        if run.awake {
            world.release(body, vec3(0.1, 0.0, 0.05), Vec3::ZERO);
        }
    }
    world
}

fn measure(run: &Run) {
    let mut world = world(run);
    let pushers: Vec<_> = (0..SPOTS).map(|_| world.add_pusher(0.01)).collect();
    let mut times = Vec::with_capacity(run.frames);
    let (mut told, mut last) = (0, 0);
    for frame in 0..run.warm + run.frames {
        let time = frame as f32 / RATE;
        for (index, pusher) in pushers.iter().enumerate() {
            let spot = vec3(index as f32 * 0.02 - 0.3, 1.1 + (time * 2.0).sin() * 0.05, 2.0);
            world.push(*pusher, run.hands.then_some(spot));
        }
        let feet = vec3((time * 0.5).sin() * 0.3, 0.0, 2.5);
        let start = Instant::now();
        world.advance(1.0 / RATE, Some(feet), |_, _| {
            told += usize::from(frame >= run.warm);
            last = frame;
        });
        if frame >= run.warm {
            times.push(start.elapsed().as_secs_f64() * 1e6);
        }
    }
    let average = times.iter().sum::<f64>() / times.len() as f64;
    times.sort_by(f64::total_cmp);
    println!(
        "{:<8} {average:8.1} us average, {:8.1} us at 99%, {:6.1} moved a frame, last at {:.1} s",
        run.name,
        times[times.len() * 99 / 100],
        told as f64 / run.frames as f64,
        last as f32 / RATE,
    );
}

fn cars(count: usize, driven: bool) {
    let mut world = RigidBodies::new(0.2, 1.7);
    let side = 251;
    let height = |index: usize| {
        let (x, z) = ((index % side) as f32, (index / side) as f32);
        ((x * 0.21).sin() + (z * 0.17).cos()) * 0.6
    };
    let heights: Vec<_> = (0..side * side).map(height).collect();
    world.add_terrain(&Terrain {
        heights: &heights,
        columns: side,
        origin: vec3(-250.0, 0.0, -250.0),
        spacing: 2.0,
    });
    let corner = |index: usize, bit: usize| if index >> bit & 1 == 0 { -1.0 } else { 1.0 };
    let corners = (0..8).map(|index| {
        vec3(
            0.85 * corner(index, 0),
            0.35 * corner(index, 1),
            2.0 * corner(index, 2),
        )
    });
    let Some(shape) = Shape::hull(corners) else { return };
    let wheels = [0, 1, 2, 3].map(|index| WheelDesc {
        mount: vec3(0.8 * corner(index, 0), 0.0, 1.3 * corner(index, 1)),
        radius: 0.34,
        travel: 0.25,
        steers: index < 2,
        driven: index > 1,
        handbrake: index > 1,
    });
    let cars: Vec<_> = (0..count)
        .map(|index| {
            world.add_vehicle(&VehicleDesc {
                shape: &shape,
                body: BodyDesc {
                    rotation: Quat::IDENTITY,
                    position: vec3(
                        (index % 10) as f32 * 14.0 - 63.0,
                        2.0,
                        (index / 10) as f32 * 14.0 - 63.0,
                    ),
                    mass: 1200.0,
                    friction: 0.4,
                    bounce: 0.1,
                    drag: 0.0,
                    buoyancy: 1.0,
                },
                center: vec3(0.0, -0.2, 0.0),
                wheels: &wheels,
                sag: 0.4,
                damping: 0.5,
                grip: 1.1,
                force: 8000.0,
                power: 140_000.0,
                fastest: 55.0,
                brake: 16_000.0,
                steering: 0.6,
            })
        })
        .collect();
    let mut times = Vec::with_capacity(600);
    for frame in 0..1200 {
        for (index, car) in cars.iter().enumerate().filter(|_| driven) {
            let turn = ((frame + index * 37) as f32 * 0.01).sin();
            world.drive(
                *car,
                Controls {
                    throttle: if world.vehicle_speed(*car) < 14.0 {
                        0.6
                    } else {
                        0.0
                    },
                    steer: turn,
                    ..Controls::default()
                },
            );
        }
        let start = Instant::now();
        world.advance(1.0 / 60.0, None, |_, _| {});
        if frame >= 600 {
            times.push(start.elapsed().as_secs_f64() * 1e6);
        }
    }
    let average = times.iter().sum::<f64>() / times.len() as f64;
    times.sort_by(f64::total_cmp);
    let what = if driven { "driven" } else { "parked" };
    println!(
        "{count} cars {what}: {average:.1} us average, {:.1} us at 99%",
        times[times.len() * 99 / 100]
    );
}

fn main() {
    let run = |name, bodies, awake, hands, warm, frames| Run {
        name,
        bodies,
        awake,
        hands,
        warm,
        frames,
    };
    for run in [
        run("idle", 60, false, false, 100, 3000),
        run("hands", 60, false, true, 100, 3000),
        run("falling", 200, true, false, 0, 150),
        run("settled", 200, true, false, 900, 600),
    ] {
        measure(&run);
    }
    cars(1, true);
    cars(100, true);
    cars(100, false);
}
