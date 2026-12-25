use thrust_asset::{Mesh, Vertex, encode_normal};
use thrust_core::math::{Vec3, vec3};

const STEP: f32 = 2e-4;

pub fn melt(a: f32, b: f32, width: f32) -> f32 {
    let share = (width - (a - b).abs()).max(0.0) / width;
    a.min(b) - share * share * width * 0.25
}

pub fn bar(place: Vec3, from: (Vec3, f32), to: (Vec3, f32)) -> f32 {
    let line = to.0 - from.0;
    let share = ((place - from.0).dot(line) / line.length_squared().max(1e-12)).clamp(0.0, 1.0);
    place.distance(from.0 + line * share) - (from.1 + (to.1 - from.1) * share)
}

pub fn slope(distance: &impl Fn(Vec3) -> f32, place: Vec3) -> Vec3 {
    let along = |axis: Vec3| distance(place + axis * STEP) - distance(place - axis * STEP);
    vec3(along(Vec3::X), along(Vec3::Y), along(Vec3::Z)).normalize_or(Vec3::Y)
}

pub fn solid(distance: impl Fn(Vec3) -> f32, low: Vec3, high: Vec3, cell: f32) -> Mesh {
    let count = ((high - low) / cell).ceil().as_uvec3() + 1;
    let [wide, tall, deep] = count.to_array().map(|side| side as usize);
    let at = |x: usize, y: usize, z: usize| x + wide * (y + tall * z);
    let corner = |x: usize, y: usize, z: usize| low + vec3(x as f32, y as f32, z as f32) * cell;
    let mut field = Vec::with_capacity(wide * tall * deep);
    for z in 0..deep {
        for y in 0..tall {
            for x in 0..wide {
                field.push(distance(corner(x, y, z)));
            }
        }
    }
    let mut mesh = Mesh::default();
    let mut names = vec![u32::MAX; field.len()];
    for z in 0..deep - 1 {
        for y in 0..tall - 1 {
            for x in 0..wide - 1 {
                let near: [f32; 8] =
                    std::array::from_fn(|i| field[at(x + (i & 1), y + (i >> 1 & 1), z + (i >> 2))]);
                let inside = near.iter().filter(|value| **value < 0.0).count();
                if inside == 0 || inside == 8 {
                    continue;
                }
                let (mut sum, mut crossings) = (Vec3::ZERO, 0.0);
                for a in 0..8usize {
                    for axis in 0..3 {
                        let b = a | 1 << axis;
                        if a == b || (near[a] < 0.0) == (near[b] < 0.0) {
                            continue;
                        }
                        let spot = |i: usize| vec3((i & 1) as f32, (i >> 1 & 1) as f32, (i >> 2) as f32);
                        sum += spot(a).lerp(spot(b), near[a] / (near[a] - near[b]));
                        crossings += 1.0;
                    }
                }
                let mut place = corner(x, y, z) + sum / crossings * cell;
                let normal = slope(&distance, place);
                place -= normal * distance(place).clamp(-cell * 0.5, cell * 0.5);
                names[at(x, y, z)] = mesh.vertices.len() as u32;
                mesh.vertices.push(Vertex {
                    position: place.to_array(),
                    normal: encode_normal(normal.to_array()),
                    uv: [place.x, place.z],
                });
            }
        }
    }
    let strides = [1, wide, wide * tall];
    for z in 1..deep - 1 {
        for y in 1..tall - 1 {
            for x in 1..wide - 1 {
                let here = at(x, y, z);
                for axis in 0..3 {
                    let (first, second) = (field[here] < 0.0, field[here + strides[axis]] < 0.0);
                    if first == second {
                        continue;
                    }
                    let (u, v) = (strides[(axis + 1) % 3], strides[(axis + 2) % 3]);
                    let ring = [here - u - v, here - v, here, here - u].map(|cell| names[cell]);
                    let [a, b, c, d] = if first {
                        ring
                    } else {
                        [ring[3], ring[2], ring[1], ring[0]]
                    };
                    mesh.indices.extend_from_slice(&[a, b, c, a, c, d]);
                }
            }
        }
    }
    mesh
}
