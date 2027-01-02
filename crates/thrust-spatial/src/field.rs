mod triangle;

use crate::{Aabb, Bvh};
use thrust_core::math::{IVec3, UVec3, Vec3, uvec3};
use thrust_core::{Error, Result};

const CELLS: u32 = 8;
const POINTS: u32 = CELLS + 1;
const BLOCK: u32 = 3;
const DOUBT: f32 = 0.01;
const NOISE: f32 = 4.0 * f32::EPSILON;
const SAMPLES: usize = (POINTS * POINTS * POINTS) as usize;
const OUTSIDE: u32 = u32::MAX;
const INSIDE: u32 = u32::MAX - 1;
const WHOLE: f32 = i16::MAX as f32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FieldDesc {
    pub spacing: f32,
    pub band: f32,
    pub most_bytes: usize,
}

impl Default for FieldDesc {
    fn default() -> Self {
        Self {
            spacing: 0.02,
            band: 0.1,
            most_bytes: 16 << 20,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Near {
    pub distance: f32,
    pub normal: Vec3,
}

#[derive(Clone, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DistanceField {
    corner: Vec3,
    spacing: f32,
    band: f32,
    size: UVec3,
    bricks: Vec<u32>,
    samples: Vec<i16>,
}

struct Close {
    away: f32,
    way: Vec3,
    index: u32,
}

fn sample_of(cell: UVec3) -> usize {
    ((cell.z * POINTS + cell.y) * POINTS + cell.x) as usize
}

fn grid(size: UVec3) -> impl Iterator<Item = UVec3> {
    (0..size.z).flat_map(move |z| (0..size.y).flat_map(move |y| (0..size.x).map(move |x| uvec3(x, y, z))))
}

fn too_large() -> Error {
    Error::new("spatial.field", "the field needs more memory than it may take")
}

impl DistanceField {
    pub fn new(points: &[Vec3], triangles: &[[u32; 3]], desc: &FieldDesc) -> Result<Self> {
        let wrong = |text: &str| Err(Error::new("spatial.field", text.to_owned()));
        if !(desc.spacing > 0.0 && desc.band >= desc.spacing) {
            return wrong("the band must be at least one spacing wide");
        }
        if points.iter().any(|point| !point.is_finite()) {
            return wrong("a point is not finite");
        }
        if triangles
            .iter()
            .flatten()
            .any(|corner| *corner as usize >= points.len())
        {
            return wrong("a triangle names a point that does not exist");
        }
        let mut triangles = triangle::read(points, triangles);
        let Some(first) = triangles.first() else {
            return wrong("a field needs triangles");
        };
        let mut bounds: Vec<_> = triangles
            .iter()
            .map(|triangle| {
                let [a, b, c] = triangle.corners;
                Aabb::new(a.min(b).min(c), a.max(b).max(c))
            })
            .collect();
        let whole = bounds
            .iter()
            .fold(Aabb::point(first.corners[0]), |all, one| all.union(one));
        let whole = whole.expand(desc.band + desc.spacing);
        let side = desc.spacing * CELLS as f32;
        let wide = ((whole.max - whole.min) / side).ceil();
        let count = wide.as_dvec3().element_product();
        if count * 4.0 > desc.most_bytes as f64 {
            return Err(too_large());
        }
        let size = wide.as_uvec3().max(UVec3::ONE);
        let mut field = Self {
            corner: whole.min,
            spacing: desc.spacing,
            band: desc.band,
            size,
            bricks: Vec::with_capacity(size.element_product() as usize),
            samples: Vec::new(),
        };
        for triangle in &mut triangles {
            triangle.shift(-field.corner);
        }
        for own in &mut bounds {
            *own = Aabb::new(own.min - field.corner, own.max - field.corner);
        }
        let tree = Bvh::build(&bounds);
        let (mut close, mut kept) = (Vec::new(), Vec::new());
        for brick in grid(size) {
            let low = brick.as_vec3() * side;
            let own = Aabb::new(low, low + side);
            close.clear();
            tree.query(&own.expand(desc.band), |index| close.push(index));
            let state = if close.is_empty() {
                field.beside(brick)
            } else {
                field.fill(low, &close, &triangles, &mut kept)
            };
            field.bricks.push(state);
            if field.bytes() > desc.most_bytes {
                return Err(too_large());
            }
        }
        field.samples.shrink_to_fit();
        Ok(field)
    }

    fn beside(&self, brick: UVec3) -> u32 {
        if brick.x == 0 {
            return OUTSIDE;
        }
        match self.bricks[self.bricks.len() - 1] {
            before @ (OUTSIDE | INSIDE) => before,
            before => {
                let last = before as usize * SAMPLES + sample_of(uvec3(CELLS, 0, 0));
                if self.samples[last] < 0 { INSIDE } else { OUTSIDE }
            }
        }
    }

    fn fill(
        &mut self,
        low: Vec3,
        close: &[u32],
        triangles: &[triangle::Triangle],
        kept: &mut Vec<Close>,
    ) -> u32 {
        let start = self.samples.len();
        self.samples.resize(start + SAMPLES, 0);
        let noise = low.abs().max_element() * NOISE;
        let doubt = self.spacing * DOUBT + 4.0 * noise;
        let blurred = noise / DOUBT;
        for block in grid(UVec3::splat(POINTS / BLOCK)) {
            let middle = block * BLOCK + 1;
            let around = low + middle.as_vec3() * self.spacing;
            let (mut nearest, mut shore) = (f32::MAX, around);
            kept.clear();
            for index in close {
                let triangle = &triangles[*index as usize];
                let found = triangle::closest(triangle.corners, around).0;
                let (way, away) = (around - found).normalize_and_length();
                let way = if away > blurred { way } else { Vec3::ZERO };
                if away < nearest {
                    (nearest, shore) = (away, found);
                }
                kept.push(Close {
                    away,
                    way,
                    index: *index,
                });
            }
            let widest = nearest + 2.0 * self.spacing * Vec3::ONE.length() + doubt;
            kept.retain(|close| close.away.is_nan() || close.away <= widest);
            for step in grid(UVec3::splat(BLOCK)) {
                let cell = block * BLOCK + step;
                let place = low + cell.as_vec3() * self.spacing;
                let moved = (step.as_vec3() - 1.0) * self.spacing;
                let mut reach = place.distance(shore) + doubt;
                let (mut least, mut side) = (f32::MAX, 0.0f32);
                for close in &*kept {
                    if close.away + close.way.dot(moved) > reach {
                        continue;
                    }
                    let (squared, facing) = triangles[close.index as usize].distance(place);
                    if squared < least {
                        (least, side) = (squared, facing);
                        reach = reach.min(squared.sqrt() + doubt);
                    }
                }
                let share = (least.sqrt() / self.band).min(1.0) * WHOLE;
                self.samples[start + sample_of(cell)] = share.copysign(side) as i16;
            }
        }
        (start / SAMPLES) as u32
    }

    pub fn bytes(&self) -> usize {
        self.bricks.len() * 4 + self.samples.len() * 2
    }

    pub fn band(&self) -> f32 {
        self.band
    }

    pub fn bounds(&self) -> Aabb {
        let size = self.size.as_vec3() * (self.spacing * CELLS as f32);
        Aabb::new(self.corner, self.corner + size)
    }

    pub fn is_inside(&self, place: Vec3) -> bool {
        self.at(place)
            .map_or_else(|| self.brick(place) == INSIDE, |near| near.distance < 0.0)
    }

    fn brick(&self, place: Vec3) -> u32 {
        let brick = ((place - self.corner) / (self.spacing * CELLS as f32))
            .floor()
            .as_ivec3();
        if brick.cmplt(IVec3::ZERO).any() || brick.cmpge(self.size.as_ivec3()).any() {
            return OUTSIDE;
        }
        let brick = brick.as_uvec3();
        self.bricks[((brick.z * self.size.y + brick.y) * self.size.x + brick.x) as usize]
    }

    pub fn at(&self, place: Vec3) -> Option<Near> {
        let spot = (place - self.corner) / self.spacing;
        let cell = spot.floor();
        let brick = self.brick(self.corner + (cell + 0.5) * self.spacing);
        if brick >= INSIDE {
            return None;
        }
        let part = spot - cell;
        let start = brick as usize * SAMPLES + sample_of(cell.as_uvec3() % CELLS);
        let samples = &self.samples[start..start + sample_of(UVec3::ONE) + 1];
        let along = [
            0,
            sample_of(UVec3::Y),
            sample_of(UVec3::Z),
            sample_of(uvec3(0, 1, 1)),
        ];
        let ends = along.map(|line| [samples[line], samples[line + 1]].map(f32::from));
        let [a, b, c, d] = ends.map(|[from, to]| from + (to - from) * part.x);
        let (low, high) = (a + (b - a) * part.y, c + (d - c) * part.y);
        let share = low + (high - low) * part.z;
        if share.abs() >= WHOLE - 1.0 {
            return None;
        }
        let [e, f, g, h] = ends.map(|[from, to]| to - from);
        let (near, far) = (e + (f - e) * part.y, g + (h - g) * part.y);
        let slope = Vec3::new(
            near + (far - near) * part.z,
            (b - a) + ((d - c) - (b - a)) * part.z,
            high - low,
        );
        Some(Near {
            distance: share * (self.band / WHOLE),
            normal: slope.normalize_or(Vec3::Y),
        })
    }
}

#[cfg(test)]
mod tests;
