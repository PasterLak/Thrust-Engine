use super::{Globe, Relief, Rough, Space};
use thrust_core::math::{DVec3, Quat, Vec3, dvec3, vec3};
use thrust_core::world::Place;

pub const RADIUS: f64 = 6.371e6;
const MOON: f64 = 1.7374e6;
const AU: f64 = 1.495_978_707e11;

pub struct Stop {
    pub name: &'static str,
    pub height: f64,
    pub pitch: f32,
}

pub const STOPS: [Stop; 6] = [
    Stop {
        name: "orbit",
        height: 4.0e5,
        pitch: -0.42,
    },
    Stop {
        name: "high",
        height: 6.0e4,
        pitch: -0.3,
    },
    Stop {
        name: "clouds",
        height: 9000.0,
        pitch: -0.22,
    },
    Stop {
        name: "valley",
        height: 1500.0,
        pitch: -0.12,
    },
    Stop {
        name: "low",
        height: 150.0,
        pitch: -0.05,
    },
    Stop {
        name: "ground",
        height: 1.8,
        pitch: 0.03,
    },
];

pub struct World {
    pub globe: Globe,
    pub relief: Rough,
    pub top: f64,
}

fn landing_place(relief: &Rough) -> DVec3 {
    let mut best = (f64::MIN, DVec3::Y);
    for index in 0..4000 {
        let y = 0.75 - f64::from(index) / 4000.0 * 1.5;
        let angle = f64::from(index) * 2.399_963;
        let flat = (1.0 - y * y).sqrt();
        let direction = dvec3(angle.cos() * flat, y, angle.sin() * flat);
        let here = relief.height(direction, 500.0);
        if relief.sea && here < 5.0 {
            continue;
        }
        let side = direction.any_orthonormal_vector();
        let other = direction.cross(side);
        let ring = (0..12).map(|step| {
            let turn = f64::from(step) * std::f64::consts::FRAC_PI_6;
            let spot = direction + (side * turn.cos() + other * turn.sin()) * (9_000.0 / relief.radius);
            relief.height(spot.normalize(), 500.0)
        });
        let highest = ring.fold(0.0, f64::max);
        let score = highest - here * 1.3;
        if score > best.0 {
            best = (score, direction);
        }
    }
    best.1
}

pub fn world(relief: Rough, globe: Globe) -> World {
    let direction = landing_place(&relief);
    let turn = Quat::from_rotation_arc(direction.as_vec3(), Vec3::Y);
    let up = turn.as_dquat().normalize().inverse() * DVec3::Y;
    World {
        globe: Globe { turn, ..globe },
        top: relief.height(up, 1.0),
        relief,
    }
}

pub fn space(world: &World, height: f64) -> Space {
    let sun = Globe {
        place: Place::meters(dvec3(-0.72, 0.42, -0.55).normalize() * AU),
        radius: 6.957e8,
        glow: vec3(1.0, 0.86, 0.62) * 60.0,
        ..Globe::default()
    };
    Space {
        globes: vec![sun, world.globe],
        star: 0,
        air: if world.globe.air_depth > 0.0 {
            (-(height / 16_000.0).powi(2)).exp() as f32
        } else {
            0.0
        },
    }
}

pub fn worlds() -> [World; 2] {
    let earth = world(
        Rough::earth(RADIUS, 11),
        Globe {
            place: Place::meters(DVec3::X * 1.0e9),
            radius: RADIUS,
            clouds: 0.5,
            air: vec3(0.24, 0.45, 1.0),
            air_depth: 1.2e4,
            ..Globe::default()
        },
    );
    let moon = world(
        Rough::moon(MOON, 4),
        Globe {
            place: Place::meters(DVec3::Z * 4.0e8),
            radius: MOON,
            ..Globe::default()
        },
    );
    [earth, moon]
}
