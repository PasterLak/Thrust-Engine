use std::f32::consts::TAU;
use std::path::Path;
use thrust_asset::{Mesh, Vertex, encode_normal, save_png};
use thrust_core::math::{Affine3A, Quat, Vec3, vec3};
use thrust_core::{Random, Result};
use thrust_raster::{
    Environment, Instance, LightSource, Material, MaterialFlags, MaterialId, MeshId, Motion, SceneDesc,
    SceneMesh, Visibility,
};

pub const SHORE: f32 = 26.0;
const SIDE: usize = 256;

fn picture(folder: &Path, name: &str, texel: impl Fn(usize, usize) -> [u8; 3]) -> Result<String> {
    let mut pixels = Vec::with_capacity(SIDE * SIDE * 4);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let [red, green, blue] = texel(x, y);
            pixels.extend([red, green, blue, 255]);
        }
    }
    let file = format!("{name}.png");
    save_png(&folder.join(&file), [SIDE as u32; 2], &pixels)?;
    Ok(file)
}

fn speckle(x: usize, y: usize) -> f32 {
    let mut random = Random::new((x * 7919 + y * 104_729 + 3) as u64);
    random.unit()
}

fn brick(x: usize, y: usize) -> (bool, usize) {
    let row = y / 32;
    let shifted = (x + (row % 2) * 32) % SIDE;
    let gap = y % 32 < 3 || shifted % 64 < 3;
    (gap, row * 8 + shifted / 64)
}

pub fn write_textures(folder: &Path) -> Result<()> {
    picture(folder, "brick", |x, y| {
        let (gap, number) = brick(x, y);
        let shade = 0.8 + 0.25 * speckle(number, 1) + 0.1 * speckle(x, y);
        let color = if gap {
            [150.0, 146.0, 138.0]
        } else {
            [165.0, 82.0, 62.0]
        };
        color.map(|value| (value * shade).min(255.0) as u8)
    })?;
    picture(folder, "brick_normal", |x, y| {
        let slope = |ahead: bool, behind: bool| match (ahead, behind) {
            (true, false) => 208,
            (false, true) => 48,
            _ => 128,
        };
        let gap = |x: usize, y: usize| brick(x % SIDE, y % SIDE).0;
        [
            slope(gap(x + 2, y), gap(x + SIDE - 2, y)),
            slope(gap(x, y + SIDE - 2), gap(x, y + 2)),
            220,
        ]
    })?;
    picture(folder, "brick_arm", |x, y| {
        if brick(x, y).0 {
            [170, 240, 0]
        } else {
            [255, 190, 0]
        }
    })?;
    picture(folder, "grass", |x, y| {
        let shade = 0.7 + 0.45 * speckle(x / 2, y / 2);
        [88.0, 104.0, 52.0].map(|value| (value * shade) as u8)
    })?;
    let leaf = |x: usize, y: usize| {
        let (cell, x, y) = (x / 32 + y / 32 * 8, x % 32, y % 32);
        let (x, y) = (x as f32 / 16.0 - 1.0, y as f32 / 16.0 - 1.0);
        speckle(cell, 5) > 0.25 && x * x * 2.2 + y * y < 0.8
    };
    picture(folder, "leaf", |x, y| {
        let shade = 0.7 + 0.5 * speckle(x / 32, y / 32);
        [70.0, 112.0, 42.0].map(|value| (value * shade) as u8)
    })?;
    picture(folder, "leaf.alpha", |x, y| [if leaf(x, y) { 255 } else { 0 }; 3])?;
    Ok(())
}

pub fn block(mesh: &mut Mesh, low: Vec3, high: Vec3, scale: f32) {
    for axis in 0..3 {
        for sign in [-1.0, 1.0] {
            let mut normal = Vec3::ZERO;
            normal[axis] = sign;
            let right = if axis == 1 { Vec3::X } else { Vec3::Y.cross(normal) };
            let up = normal.cross(right);
            let (middle, half) = ((low + high) * 0.5, (high - low) * 0.5);
            let reach = |direction: Vec3| (direction.abs() * half).element_sum();
            let (wide, tall) = (reach(right), reach(up));
            let center = middle + normal * reach(normal);
            let corner = |x: f32, y: f32| (center + right * (x * wide) + up * (y * tall)).to_array();
            let (u, v) = (wide * 2.0 * scale, tall * 2.0 * scale);
            mesh.quad(
                [
                    corner(-1.0, -1.0),
                    corner(1.0, -1.0),
                    corner(1.0, 1.0),
                    corner(-1.0, 1.0),
                ],
                [[0.0, v], [u, v], [u, 0.0], [0.0, 0.0]],
                normal.to_array(),
            );
        }
    }
}

pub fn ball(rings: u32) -> Mesh {
    let mut mesh = Mesh::default();
    let columns = rings * 2;
    for ring in 0..=rings {
        for column in 0..=columns {
            let (v, u) = (ring as f32 / rings as f32, column as f32 / columns as f32);
            let (up, around) = (v * TAU * 0.5, u * TAU);
            let normal = vec3(up.sin() * around.cos(), up.cos(), up.sin() * around.sin());
            mesh.vertices.push(Vertex {
                position: normal.to_array(),
                normal: encode_normal(normal.to_array()),
                uv: [u, v],
            });
        }
    }
    for corner in (0..rings).flat_map(|ring| (0..columns).map(move |column| ring * (columns + 1) + column)) {
        let below = corner + columns + 1;
        mesh.indices
            .extend([corner, corner + 1, below, corner + 1, below + 1, below]);
    }
    mesh
}

fn house() -> SceneMesh {
    let (mut walls, mut roof, mut glass) = (Mesh::default(), Mesh::default(), Mesh::default());
    block(&mut walls, vec3(-3.0, 0.0, -2.0), vec3(3.0, 3.0, 2.0), 0.4);
    for side in [-1.0f32, 1.0] {
        let normal = vec3(0.0, 0.8, 0.6 * side);
        let x = 3.4 * side;
        roof.quad(
            [
                [-x, 2.85, 2.4 * side],
                [x, 2.85, 2.4 * side],
                [x, 4.65, 0.0],
                [-x, 4.65, 0.0],
            ],
            [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            normal.to_array(),
        );
        let base = walls.vertices.len() as u32;
        for (position, uv) in [
            ([3.0 * side, 3.0, 2.0], [0.0, 0.0]),
            ([3.0 * side, 3.0, -2.0], [1.6, 0.0]),
            ([3.0 * side, 4.5, 0.0], [0.8, -0.6]),
        ] {
            let normal = encode_normal([side, 0.0, 0.0]);
            walls.vertices.push(Vertex { position, normal, uv });
        }
        let turned = if side > 0.0 { [0, 1, 2] } else { [0, 2, 1] };
        walls.indices.extend(turned.map(|index| index + base));
        block(
            &mut glass,
            vec3(1.5 * side - 0.5, 1.2, 1.95),
            vec3(1.5 * side + 0.5, 2.2, 2.03),
            1.0,
        );
    }
    SceneMesh {
        parts: vec![
            (MaterialId(1), walls),
            (MaterialId(2), roof),
            (MaterialId(3), glass),
        ],
        flexible: false,
    }
}

fn tree(random: &mut Random) -> SceneMesh {
    let (mut trunk, mut leaves) = (Mesh::default(), Mesh::default());
    block(&mut trunk, vec3(-0.15, 0.0, -0.15), vec3(0.15, 2.6, 0.15), 1.0);
    for _ in 0..46 {
        let place = vec3(random.unit() - 0.5, random.unit() - 0.5, random.unit() - 0.5) * 2.6;
        let turn = Quat::from_rotation_y(random.unit() * TAU) * Quat::from_rotation_x(random.unit() - 0.5);
        let (right, up) = (turn * Vec3::X * 0.8, turn * Vec3::Y * 0.8);
        let center = place + Vec3::Y * 3.4;
        let corner = |x: f32, y: f32| (center + right * x + up * y).to_array();
        leaves.quad(
            [
                corner(-1.0, -1.0),
                corner(1.0, -1.0),
                corner(1.0, 1.0),
                corner(-1.0, 1.0),
            ],
            [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
            (place.normalize_or(Vec3::Y) + Vec3::Y * 0.3)
                .normalize()
                .to_array(),
        );
    }
    SceneMesh {
        parts: vec![(MaterialId(4), trunk), (MaterialId(5), leaves)],
        flexible: false,
    }
}

fn tuft(random: &mut Random) -> SceneMesh {
    let mut blades = Mesh::default();
    for _ in 0..9 {
        let foot = vec3(random.unit() - 0.5, 0.0, random.unit() - 0.5) * 0.7;
        let turn = Quat::from_rotation_y(random.unit() * TAU);
        let (right, lean) = (turn * Vec3::X * 0.025, turn * Vec3::Z);
        let top = foot + Vec3::Y * (0.25 + random.unit() * 0.25) + lean * 0.1;
        let u = random.unit();
        blades.quad(
            [
                (foot - right).to_array(),
                (foot + right).to_array(),
                (top + right * 0.2).to_array(),
                (top - right * 0.2).to_array(),
            ],
            [[u, 0.0], [u, 0.0], [u, 1.0], [u, 1.0]],
            (lean + Vec3::Y * 0.4).normalize().to_array(),
        );
    }
    SceneMesh {
        parts: vec![(MaterialId(6), blades)],
        flexible: false,
    }
}

fn flat(material: usize, [low, high]: [[f32; 2]; 2], height: f32, uvs: [[f32; 2]; 4]) -> SceneMesh {
    let mut mesh = Mesh::default();
    mesh.quad(
        [
            [low[0], height, high[1]],
            [high[0], height, high[1]],
            [high[0], height, low[1]],
            [low[0], height, low[1]],
        ],
        uvs,
        [0.0, 1.0, 0.0],
    );
    SceneMesh {
        parts: vec![(MaterialId(material), mesh)],
        flexible: false,
    }
}

fn materials() -> Vec<Material> {
    let color = |color: [f32; 3], roughness| Material {
        color,
        roughness,
        ..Material::default()
    };
    let map = |name: &str| Some(format!("{name}.png"));
    vec![
        Material {
            albedo: map("grass"),
            ..color([1.0; 3], 0.95)
        },
        Material {
            albedo: map("brick"),
            normal: map("brick_normal"),
            arm: map("brick_arm"),
            ..color([1.0; 3], 1.0)
        },
        color([0.16, 0.07, 0.06], 0.7),
        color([0.03, 0.035, 0.04], 0.08),
        color([0.12, 0.08, 0.05], 0.9),
        Material {
            albedo: map("leaf"),
            cutout: true,
            flags: MaterialFlags::FOLIAGE,
            ..color([1.0; 3], 0.6)
        },
        Material {
            flags: MaterialFlags::GRASS,
            ..color([1.0; 3], 0.6)
        },
        Material {
            flags: MaterialFlags::SEA,
            ..color([1.0; 3], 0.05)
        },
        color([0.32, 0.28, 0.2], 0.95),
        Material {
            metal: 1.0,
            ..color([0.9, 0.7, 0.4], 0.25)
        },
        Material {
            flags: MaterialFlags::LAMP,
            emissive: 9.0,
            ..color([0.8, 0.75, 0.6], 0.5)
        },
    ]
}

pub fn placed(mesh: usize, position: Vec3, turn: f32, size: f32, motion: Motion) -> Instance {
    Instance {
        mesh: MeshId(mesh),
        transform: Affine3A::from_scale_rotation_translation(
            Vec3::splat(size),
            Quat::from_rotation_y(turn),
            position,
        ),
        visibility: Visibility::Solid,
        motion,
    }
}

pub fn village(grass: usize, trees: usize) -> SceneDesc {
    let mut random = Random::new(11);
    let still = Motion::Still;
    let tiles = 60.0;
    let mut post = Mesh::default();
    block(&mut post, vec3(-0.06, 0.0, -0.06), vec3(0.06, 2.8, 0.06), 1.0);
    let mut head = Mesh::default();
    block(&mut head, vec3(-0.15, 2.8, -0.15), vec3(0.15, 3.15, 0.15), 1.0);
    let meshes = vec![
        flat(
            0,
            [[-120.0, -200.0], [120.0, SHORE]],
            0.0,
            [[0.0, 0.0], [tiles, 0.0], [tiles, tiles], [0.0, tiles]],
        ),
        house(),
        tree(&mut random),
        tuft(&mut random),
        flat(
            7,
            [[-400.0, SHORE], [400.0, SHORE + 500.0]],
            -0.25,
            [[60.0, 0.0], [60.0, 0.0], [0.05, 0.0], [0.05, 0.0]],
        ),
        flat(8, [[-400.0, SHORE], [400.0, SHORE + 4.0]], -0.45, [[0.0; 2]; 4]),
        SceneMesh {
            parts: vec![(MaterialId(9), ball(24))],
            flexible: false,
        },
        SceneMesh {
            parts: vec![(MaterialId(4), post), (MaterialId(10), head)],
            flexible: false,
        },
    ];
    let mut instances = vec![
        placed(0, Vec3::ZERO, 0.0, 1.0, still),
        placed(4, Vec3::ZERO, 0.0, 1.0, still),
        placed(5, Vec3::ZERO, 0.0, 1.0, still),
        placed(6, vec3(2.0, 0.7, 11.0), 0.0, 0.7, still),
    ];
    let mut lights = Vec::new();
    for index in 0..12 {
        let side = if index % 2 == 0 { -1.0 } else { 1.0 };
        let z = 10.0 - (index / 2) as f32 * 10.0;
        let turn = 0.12 * random.unit() - side * 0.25 * TAU;
        instances.push(placed(1, vec3(side * 9.0, 0.0, z), turn, 1.0, still));
        let foot = vec3(side * 4.0, 0.0, z - 4.0);
        instances.push(placed(7, foot, 0.0, 1.0, still));
        lights.push(LightSource {
            position: (foot + Vec3::Y * 2.95).to_array(),
            radius: 12.0,
            color: [9.0, 5.8, 3.0],
        });
    }
    for index in 0..trees {
        let near = index < 40;
        let reach = if near { 30.0 } else { 100.0 };
        let mut place = vec3(random.unit() - 0.5, 0.0, 0.0) * 2.0 * reach;
        place.x += 14.0 * place.x.signum();
        place.z = SHORE - 3.0 - random.unit() * if near { 70.0 } else { 200.0 };
        let turn = random.unit() * TAU;
        let size = 0.8 + random.unit() * 0.7;
        instances.push(placed(2, place, turn, size, Motion::Sway { strength: 0.05 }));
    }
    for _ in 0..grass {
        let mut place = vec3(random.unit() - 0.5, 0.0, 0.0) * 60.0;
        place.x += 2.5 * place.x.signum();
        place.z = SHORE - 1.0 - random.unit() * 70.0;
        let turn = random.unit() * TAU;
        instances.push(placed(3, place, turn, 1.0, Motion::Grass { strength: 0.3 }));
    }
    SceneDesc {
        materials: materials(),
        meshes,
        instances,
        lights,
        ..SceneDesc::default()
    }
}

pub struct Shot {
    pub name: &'static str,
    pub eye: Vec3,
    pub target: Vec3,
    pub environment: Environment,
}

pub fn shots() -> [Shot; 4] {
    let weather = Environment {
        hour: 10.0,
        cloud_cover: 0.1,
        wind: 0.3,
        wind_heading: [1.0, 0.0],
        ..Environment::default()
    };
    [
        Shot {
            name: "street",
            eye: vec3(-1.5, 2.0, 21.0),
            target: vec3(0.6, 1.4, 5.0),
            environment: weather,
        },
        Shot {
            name: "shore",
            eye: vec3(-2.0, 3.5, 17.0),
            target: vec3(6.0, 0.0, 34.0),
            environment: Environment {
                hour: 16.5,
                ..weather
            },
        },
        Shot {
            name: "mist",
            eye: vec3(1.0, 5.0, 24.0),
            target: vec3(0.0, 2.0, 0.0),
            environment: Environment {
                hour: 8.0,
                mist: 1.0,
                cloud_cover: 0.4,
                ..weather
            },
        },
        Shot {
            name: "night",
            eye: vec3(-1.5, 2.0, 21.0),
            target: vec3(0.6, 1.4, 5.0),
            environment: Environment {
                hour: 23.0,
                ..weather
            },
        },
    ]
}
