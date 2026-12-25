use super::Relief;
use bytemuck::{Pod, Zeroable};
use std::f64::consts::FRAC_PI_4;
use thrust_asset::encode_normal;
use thrust_core::math::{DVec3, Vec3};

const CELLS: usize = 32;
const FINE: usize = CELLS + 3;
const COARSE: usize = CELLS / 2 + 3;
const SKIRT: f64 = 0.02;
pub const PATCH_VERTICES: usize = FINE * FINE;
pub const PATCH_INDICES: usize = (FINE - 1) * (FINE - 1) * 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Key {
    pub face: u8,
    pub level: u8,
    pub x: u32,
    pub y: u32,
}

#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[repr(C)]
pub struct GroundVertex {
    pub place: [i16; 4],
    pub slide: [i16; 4],
    pub normals: [u32; 2],
    pub look: [u16; 4],
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Bounds {
    pub center: DVec3,
    pub radius: f64,
    pub top: f64,
    pub rise: f64,
}

pub(super) struct Scratch {
    fine: Vec<DVec3>,
    coarse: Vec<DVec3>,
    corners: Vec<[DVec3; 2]>,
}

impl Key {
    pub fn children(self) -> [Self; 4] {
        [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(x, y)| Self {
            level: self.level + 1,
            x: self.x * 2 + x,
            y: self.y * 2 + y,
            ..self
        })
    }

    pub fn direction(self, x: f64, y: f64) -> DVec3 {
        let across = f64::from(1u32 << self.level);
        let along =
            |tile: u32, part: f64| (((f64::from(tile) + part) / across * 2.0 - 1.0) * FRAC_PI_4).tan();
        let (u, v) = (along(self.x, x), along(self.y, y));
        let side = match self.face {
            0 => DVec3::new(1.0, v, -u),
            1 => DVec3::new(-1.0, v, u),
            2 => DVec3::new(u, 1.0, -v),
            3 => DVec3::new(u, -1.0, v),
            4 => DVec3::new(u, v, 1.0),
            _ => DVec3::new(-u, v, -1.0),
        };
        side.normalize()
    }
}

impl Scratch {
    pub fn new() -> Self {
        Self {
            fine: vec![DVec3::ZERO; FINE * FINE],
            coarse: vec![DVec3::ZERO; COARSE * COARSE],
            corners: vec![[DVec3::ZERO; 2]; PATCH_VERTICES],
        }
    }

    pub fn build(
        &mut self,
        key: Key,
        radius: f64,
        size: f64,
        relief: &dyn Relief,
        into: &mut [GroundVertex],
    ) -> Bounds {
        let cell = size / CELLS as f64;
        let middle = key.direction(0.5, 0.5);
        let center = middle * (radius + relief.height(middle, cell));
        let fill = |points: &mut [DVec3], side: usize, cell: f64| {
            let cells = (side - 3) as f64;
            for (index, point) in points.iter_mut().enumerate() {
                let part = |step: usize| (step as f64 - 1.0) / cells;
                let direction = key.direction(part(index % side), part(index / side));
                *point = direction * (radius + relief.height(direction, cell)) - center;
            }
        };
        fill(&mut self.fine, FINE, cell);
        fill(
            &mut self.coarse,
            COARSE,
            if key.level == 0 { cell } else { cell * 2.0 },
        );
        let (fine, coarse) = (&self.fine, &self.coarse);
        let up = |place: DVec3| (place + center).normalize();
        let normal = |points: &[DVec3], side: usize, x: usize, y: usize| {
            let at = |x: usize, y: usize| points[y * side + x];
            let across = (at(x + 1, y) - at(x - 1, y)).cross(at(x, y + 1) - at(x, y - 1));
            across.normalize() * across.dot(up(at(x, y))).signum()
        };
        let (mut reach, mut top, mut rise) = (0.0_f64, radius, 0.0_f64);
        for (index, (vertex, corner)) in into.iter_mut().zip(&mut self.corners).enumerate() {
            let (column, row) = (index % FINE, index / FINE);
            let (x, y) = (column.clamp(1, FINE - 2), row.clamp(1, FINE - 2));
            let mut place = fine[y * FINE + x];
            let (left, low) = ((x - 1) / 2 + 1, (y - 1) / 2 + 1);
            let (right, high) = (left + (x - 1) % 2, low + (y - 1) % 2);
            let (a, b) = (coarse[low * COARSE + left], coarse[high * COARSE + right]);
            let facing = normal(fine, FINE, x, y);
            let old = normal(coarse, COARSE, left, low) + normal(coarse, COARSE, right, high);
            let height = (place + center).length() - radius;
            let slide = if key.level == 0 {
                DVec3::ZERO
            } else {
                (a + b) * 0.5 - place
            };
            let look = relief.look(up(place), height, facing.dot(up(place)));
            if (column, row) != (x, y) {
                place -= up(place) * (size * SKIRT);
            }
            top = top.max(radius + height);
            reach = reach.max(place.length()).max((place + slide).length());
            rise = rise.max(place.dot(middle).abs());
            let unit = |value: f32| (value.clamp(0.0, 1.0) * 65535.0) as u16;
            let color = look.color;
            *corner = [place, slide];
            *vertex = GroundVertex {
                place: [0; 4],
                slide: [0; 4],
                normals: [facing, old.normalize()].map(|way| encode_normal(narrow(way))),
                look: [unit(color.x), unit(color.y), unit(color.z), unit(look.water)],
            };
        }
        for (vertex, [place, slide]) in into.iter_mut().zip(&self.corners) {
            [vertex.place, vertex.slide] = [place, slide].map(|way| packed(*way / reach));
        }
        Bounds {
            center,
            radius: reach,
            top,
            rise,
        }
    }
}

fn packed(way: DVec3) -> [i16; 4] {
    let part = |value: f64| (value.clamp(-1.0, 1.0) * 32767.0).round() as i16;
    [part(way.x), part(way.y), part(way.z), 0]
}

fn narrow(way: DVec3) -> [f32; 3] {
    let way: Vec3 = way.as_vec3();
    way.to_array()
}

pub fn patch_indices() -> Vec<u16> {
    let mut indices = Vec::with_capacity(PATCH_INDICES);
    for row in 0..FINE - 1 {
        for column in 0..FINE - 1 {
            let at = |x: usize, y: usize| ((row + y) * FINE + column + x) as u16;
            indices.extend([at(0, 0), at(1, 0), at(1, 1), at(0, 0), at(1, 1), at(0, 1)]);
        }
    }
    indices
}

#[cfg(test)]
mod tests {
    use super::super::{Ground, Rough};
    use super::*;
    use crate::Globe;
    use std::sync::Arc;
    use thrust_core::math::Quat;
    use thrust_core::world::Place;

    fn wide(value: [i16; 4], scale: f64) -> DVec3 {
        DVec3::new(value[0].into(), value[1].into(), value[2].into()) * (scale / 32767.0)
    }

    #[test]
    fn a_slid_patch_lies_exactly_on_its_parent() {
        let relief = Rough::earth(6.371e6, 3);
        let mut scratch = Scratch::new();
        for level in [1, 6, 14] {
            let parent = Key {
                face: 2,
                level,
                x: 1,
                y: (1 << level) - 1,
            };
            let size = 1.0e7 / f64::from(1u32 << level);
            let mut big = vec![GroundVertex::zeroed(); PATCH_VERTICES];
            let mut small = big.clone();
            let around = scratch.build(parent, 6.371e6, size, &relief, &mut big);
            for (number, child) in parent.children().into_iter().enumerate() {
                let bounds = scratch.build(child, 6.371e6, size / 2.0, &relief, &mut small);
                for (x, y) in [(0, 0), (8, 4), (16, 16), (3, 11)] {
                    let vertex = small[(y * 2 + 1) * FINE + x * 2 + 1];
                    let (column, row) = (x + number % 2 * 16 + 1, y + number / 2 * 16 + 1);
                    let wanted = wide(big[row * FINE + column].place, around.radius);
                    let found = wide(vertex.place, bounds.radius) + wide(vertex.slide, bounds.radius);
                    let found = found + (bounds.center - around.center);
                    let apart = found.distance(wanted);
                    assert!(apart < size * 1e-4, "{level} {apart}");
                }
            }
        }
    }

    #[test]
    fn drawn_ground_and_asked_height_agree() {
        let ground = Ground::new(0, Arc::new(Rough::earth(6.371e6, 3)));
        let globe = Globe {
            place: Place::meters(DVec3::new(3.0e11, 5.0e8, -2.0e12)),
            radius: 6.371e6,
            turn: Quat::from_rotation_z(0.6),
            ..Globe::default()
        };
        let turn = globe.turn.as_dquat().normalize();
        let cell = ground.finest_cell(globe.radius);
        let level = (globe.radius * 2.0 * FRAC_PI_4 / 32.0 / cell).log2().round() as u8;
        let mut patch = vec![GroundVertex::zeroed(); PATCH_VERTICES];
        for tile in [0, 40, 900] {
            let middle = 1 << (level - 1);
            let key = Key {
                face: 2,
                level,
                x: middle + tile,
                y: middle - tile,
            };
            let size = cell * 32.0;
            let bounds = Scratch::new().build(key, globe.radius, size, &*ground.relief, &mut patch);
            for index in [1 + FINE, 17 * FINE + 9, 30 * FINE + 30] {
                let local = bounds.center + wide(patch[index].place, bounds.radius);
                let above = ground.above(&globe, globe.place + turn * local);
                assert!(above.abs() < 0.02, "{tile} {index}: {above} m");
            }
        }
    }
}
