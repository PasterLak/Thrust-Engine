use super::{Globe, Ring};
use thrust_core::math::{DQuat, DVec3, Quat, Vec3, dvec3, vec3};
use thrust_core::world::Place;

const AU: f64 = 1.495_978_707e11;
pub const SUN: usize = 0;
const EARTH: usize = 3;
const MOON: usize = 4;
const JUPITER: usize = 6;
const SATURN: usize = 7;
const NEPTUNE: usize = 9;

pub struct Shot {
    pub name: &'static str,
    pub eye: Place,
    pub target: DVec3,
    pub air: f32,
    pub measured: Option<usize>,
}

fn around(distance: f64, angle: f64) -> Place {
    Place::meters(dvec3(angle.cos(), 0.0, angle.sin()) * (distance * AU))
}

pub fn system() -> Vec<Globe> {
    let globe = |place, radius, colors| Globe {
        place,
        radius,
        colors,
        ..Globe::default()
    };
    let tilted = |angle: f32| Quat::from_rotation_z(angle.to_radians());
    let earth = around(1.0, 0.0);
    let moon = earth + dvec3(2.2e8, 1.4e8, 2.8e8);
    vec![
        Globe {
            glow: vec3(1.0, 0.86, 0.62) * 60.0,
            ..globe(Place::CENTER, 6.957e8, [Vec3::ONE; 2])
        },
        globe(
            around(0.387, 1.2),
            2.4397e6,
            [vec3(0.25, 0.23, 0.21), vec3(0.4, 0.37, 0.34)],
        ),
        Globe {
            air: vec3(0.85, 0.75, 0.5),
            air_depth: 1.6e4,
            ..globe(
                around(0.723, 2.6),
                6.0518e6,
                [vec3(0.75, 0.62, 0.4), vec3(0.85, 0.74, 0.52)],
            )
        },
        Globe {
            turn: tilted(23.4),
            clouds: 0.7,
            air: vec3(0.24, 0.45, 1.0),
            air_depth: 3.0e4,
            ..globe(
                earth,
                6.371e6,
                [vec3(0.012, 0.045, 0.13), vec3(0.13, 0.16, 0.055)],
            )
        },
        globe(moon, 1.7374e6, [vec3(0.09, 0.09, 0.095), vec3(0.23, 0.225, 0.22)]),
        Globe {
            turn: tilted(25.2),
            air: vec3(0.6, 0.35, 0.2),
            air_depth: 1.8e4,
            clouds: 0.02,
            ..globe(
                around(1.524, -0.5),
                3.3895e6,
                [vec3(0.24, 0.1, 0.045), vec3(0.45, 0.21, 0.1)],
            )
        },
        Globe {
            turn: tilted(3.1),
            bands: 11.0,
            air: vec3(0.7, 0.6, 0.5),
            air_depth: 2.0e5,
            ..globe(
                around(5.203, 0.6),
                6.9911e7,
                [vec3(0.36, 0.22, 0.13), vec3(0.72, 0.62, 0.5)],
            )
        },
        Globe {
            turn: tilted(26.7),
            bands: 8.0,
            air: vec3(0.75, 0.65, 0.42),
            air_depth: 2.5e5,
            ring: Some(Ring {
                inner: 7.45e7,
                outer: 1.4022e8,
                color: vec3(0.72, 0.63, 0.48),
                cover: 0.95,
            }),
            ..globe(
                around(9.583, -1.1),
                5.8232e7,
                [vec3(0.55, 0.43, 0.24), vec3(0.75, 0.65, 0.42)],
            )
        },
        Globe {
            turn: tilted(97.8),
            bands: 2.0,
            air: vec3(0.5, 0.8, 0.85),
            air_depth: 2.0e5,
            ..globe(
                around(19.19, 2.0),
                2.5362e7,
                [vec3(0.36, 0.62, 0.66), vec3(0.42, 0.68, 0.7)],
            )
        },
        Globe {
            turn: tilted(28.3),
            bands: 5.0,
            air: vec3(0.3, 0.5, 1.0),
            air_depth: 2.0e5,
            ..globe(
                around(30.07, 3.4),
                2.4622e7,
                [vec3(0.06, 0.13, 0.42), vec3(0.12, 0.24, 0.6)],
            )
        },
    ]
}

pub fn shots(globes: &[Globe]) -> Vec<Shot> {
    let from = |index: usize, way: DVec3, name| Shot {
        name,
        eye: globes[index].place + way,
        target: -way,
        air: 0.0,
        measured: Some(index),
    };
    let sunward = |index: usize| (globes[SUN].place - globes[index].place).normalize();
    let beside = |index: usize, angle: f64, rise: f64| {
        (DQuat::from_rotation_y(angle) * sunward(index) + DVec3::Y * rise).normalize()
    };
    let earth = globes[EARTH];
    let top = earth.place + DVec3::Y * (earth.radius + 1.8);
    let orbit = earth.place + (beside(EARTH, 0.9, 1.0)) * (earth.radius + 4.0e5);
    let moon = beside(MOON, -0.9, 0.2) * (globes[MOON].radius + 9.0e5);
    vec![
        Shot {
            name: "ground",
            eye: top,
            target: globes[MOON].place - top,
            air: 1.0,
            measured: Some(MOON),
        },
        Shot {
            name: "orbit",
            eye: orbit,
            target: (earth.place - orbit).normalize() * 0.33
                + DVec3::Y.cross(orbit - earth.place).normalize(),
            air: 0.0,
            measured: None,
        },
        Shot {
            target: earth.place - (globes[MOON].place + moon),
            measured: Some(EARTH),
            ..from(MOON, moon, "moon")
        },
        from(EARTH, beside(EARTH, 0.7, 0.3) * 2.2e7, "earth"),
        from(JUPITER, beside(JUPITER, 0.8, 0.1) * 2.4e8, "jupiter"),
        Shot {
            measured: None,
            ..from(SATURN, beside(SATURN, 1.0, 0.35) * 3.4e8, "saturn")
        },
        from(NEPTUNE, beside(NEPTUNE, 1.3, 0.1) * 8.0e7, "neptune"),
        Shot {
            name: "sun",
            eye: globes[1].place + DVec3::Y * 1.0e7,
            target: globes[SUN].place - globes[1].place,
            air: 0.0,
            measured: Some(SUN),
        },
    ]
}
