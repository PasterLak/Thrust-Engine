use std::collections::{HashMap, HashSet};
use thrust_core::math::{IVec3, Mat3, Quat, Vec3, ivec3};

const DENSE: f32 = 0.7;
const MOST_NODES: usize = 8192;
const THIN: f32 = 1e-3;

#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct Bound {
    pub nodes: [u16; 8],
    pub shares: [f32; 8],
}

#[derive(Clone, Debug)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct Cell {
    pub nodes: [u16; 8],
    pub turn: Quat,
    pub set: Mat3,
}

#[derive(Clone)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct Lattice {
    pub size: Vec3,
    pub nodes: Vec<Vec3>,
    pub cells: Vec<Cell>,
    pub skin: Vec<Bound>,
    pub feelers: Vec<Bound>,
}

pub fn corner(index: usize) -> IVec3 {
    ivec3(index as i32 & 1, index as i32 >> 1 & 1, index as i32 >> 2)
}

fn crossings(from: Vec3, points: &[Vec3], triangles: &[[u32; 3]]) -> usize {
    let way = Vec3::new(0.0123, 1.0, 0.0071);
    let hits = triangles.iter().filter(|triangle| {
        let [a, b, c] = triangle.map(|corner| points[corner as usize]);
        let (one, two) = (b - a, c - a);
        let across = way.cross(two);
        let area = one.dot(across);
        if area.abs() < 1e-12 {
            return false;
        }
        let out = from - a;
        let u = out.dot(across) / area;
        let side = out.cross(one);
        let v = way.dot(side) / area;
        u >= 0.0 && v >= 0.0 && u + v <= 1.0 && two.dot(side) / area > 0.0
    });
    hits.count()
}

fn samples(points: &[Vec3], triangles: &[[u32; 3]], spacing: Vec3) -> Vec<Vec3> {
    let (mut taken, mut found) = (HashSet::new(), Vec::new());
    let mut add = |place: Vec3| {
        if taken.insert((place / spacing).round().as_ivec3()) {
            found.push(place);
        }
    };
    points.iter().for_each(|point| add(*point));
    for triangle in triangles {
        let [a, b, c] = triangle.map(|corner| points[corner as usize]);
        let steps = |way: Vec3| (way.abs() / spacing).max_element().ceil();
        let count = steps(b - a).max(steps(c - a)).max(steps(c - b)).max(1.0) as usize;
        for row in 0..=count {
            for column in 0..=count - row {
                let [u, v] = [row, column].map(|step| step as f32 / count as f32);
                add(a + (b - a) * u + (c - a) * v);
            }
        }
    }
    found
}

impl Lattice {
    pub fn new(points: &[Vec3], triangles: &[[u32; 3]], cell: f32) -> Option<Self> {
        let low = points.iter().copied().reduce(Vec3::min)?;
        let high = points.iter().copied().reduce(Vec3::max)?;
        let whole = (high - low).max(Vec3::splat(THIN));
        let count = (whole / cell.max(THIN)).round().max(Vec3::ONE);
        if (count + 1.0).element_product() > MOST_NODES as f32 {
            return None;
        }
        let size = whole / count;
        let most = count.as_ivec3() - 1;
        let home = |place: Vec3| ((place - low) / size).floor().as_ivec3().clamp(IVec3::ZERO, most);
        let touched = samples(points, triangles, size * DENSE);
        let mut used: HashSet<IVec3> = touched.iter().chain(points).map(|place| home(*place)).collect();
        for index in 0..(count.element_product() as i32) {
            let across = count.as_ivec3();
            let cell = ivec3(
                index % across.x,
                index / across.x % across.y,
                index / across.x / across.y,
            );
            let middle = low + (cell.as_vec3() + 0.5) * size;
            if crossings(middle, points, triangles) % 2 == 1 {
                used.insert(cell);
            }
        }
        let mut order: Vec<IVec3> = used.into_iter().collect();
        order.sort_unstable_by_key(|cell| ((cell.x + cell.y + cell.z) & 1, cell.z, cell.y, cell.x));
        let (mut names, mut nodes) = (HashMap::new(), Vec::new());
        let cells: Vec<Cell> = order
            .iter()
            .map(|cell| Cell {
                nodes: std::array::from_fn(|index| {
                    let at = *cell + corner(index);
                    *names.entry(at).or_insert_with(|| {
                        nodes.push(low + at.as_vec3() * size);
                        nodes.len() as u16 - 1
                    })
                }),
                turn: Quat::IDENTITY,
                set: Mat3::IDENTITY,
            })
            .collect();
        let bind = |place: &Vec3| {
            let cell = home(*place);
            let part = (*place - low) / size - cell.as_vec3();
            Bound {
                nodes: std::array::from_fn(|index| names[&(cell + corner(index))]),
                shares: std::array::from_fn(|index| {
                    let side = corner(index).as_vec3();
                    (Vec3::ONE - side - part + side * part * 2.0).element_product()
                }),
            }
        };
        Some(Self {
            size,
            skin: points.iter().map(bind).collect(),
            feelers: touched.iter().map(bind).collect(),
            nodes,
            cells,
        })
    }
}
