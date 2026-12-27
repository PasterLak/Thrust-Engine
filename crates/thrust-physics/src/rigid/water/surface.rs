use super::drops::key;
use thrust_core::math::{Vec3, ivec3, vec3};

const EVEN: f32 = 1e-5;

#[derive(Clone, Copy)]
pub enum Faces<'a> {
    List(&'a [[u32; 3]]),
    Grid([usize; 2]),
}

#[derive(Clone, Copy)]
pub struct Surface<'a> {
    pub faces: Faces<'a>,
    pub places: &'a [Vec3],
    pub edges: [Vec3; 2],
    pub fastest: f32,
}

pub struct Crowd<'a> {
    pub keys: &'a [(u64, u32)],
    pub places: &'a [Vec3],
    pub side: f32,
    pub edges: [Vec3; 2],
}

#[derive(Clone, Copy)]
pub struct Hit {
    pub far: f32,
    lean: f32,
    pub face: u32,
    pub parts: Vec3,
}

impl Hit {
    pub const NONE: Self = Self {
        far: f32::INFINITY,
        lean: 0.0,
        face: 0,
        parts: Vec3::ZERO,
    };
}

impl Faces<'_> {
    fn count(self) -> usize {
        match self {
            Self::List(list) => list.len(),
            Self::Grid([columns, rows]) => columns * rows * 2,
        }
    }

    pub fn at(self, index: usize) -> [u32; 3] {
        match self {
            Self::List(list) => list[index],
            Self::Grid([columns, _]) => {
                let cell = index / 2;
                let first = (cell / columns * (columns + 1) + cell % columns) as u32;
                let below = first + columns as u32 + 1;
                if index.is_multiple_of(2) {
                    [first, first + 1, below]
                } else {
                    [first + 1, below + 1, below]
                }
            }
        }
    }
}

fn closest([a, b, c]: [Vec3; 3], place: Vec3) -> Vec3 {
    let (ab, ac, ap) = (b - a, c - a, place - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return Vec3::X;
    }
    let bp = place - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return Vec3::Y;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let along = d1 / (d1 - d3);
        return vec3(1.0 - along, along, 0.0);
    }
    let cp = place - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return Vec3::Z;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let along = d2 / (d2 - d6);
        return vec3(1.0 - along, 0.0, along);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 >= d3 && d5 >= d6 {
        let along = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return vec3(0.0, 1.0 - along, along);
    }
    let whole = va + vb + vc;
    if whole <= 0.0 {
        return Vec3::X;
    }
    vec3(va, vb, vc) / whole
}

pub fn mix(corners: [Vec3; 3], parts: Vec3) -> Vec3 {
    corners[0] * parts.x + corners[1] * parts.y + corners[2] * parts.z
}

impl Surface<'_> {
    pub fn corners(&self, face: u32) -> [Vec3; 3] {
        self.faces
            .at(face as usize)
            .map(|corner| self.places[corner as usize])
    }

    pub fn normal(&self, face: u32) -> Vec3 {
        let [a, b, c] = self.corners(face);
        (b - a).cross(c - a).normalize_or(Vec3::Y)
    }

    pub fn meets(&self, [low, high]: [Vec3; 2], reach: f32) -> bool {
        self.edges[0].cmple(high + reach).all() && self.edges[1].cmpge(low - reach).all()
    }

    pub fn search(&self, crowd: &Crowd<'_>, reach: f32, hits: &mut [Hit]) {
        let cell = |place: Vec3| (place / crowd.side).floor().as_ivec3();
        for face in 0..self.faces.count() as u32 {
            let corners = self.corners(face);
            let low = corners[0].min(corners[1]).min(corners[2]) - reach;
            let high = corners[0].max(corners[1]).max(corners[2]) + reach;
            if low.cmpgt(crowd.edges[1]).any() || high.cmplt(crowd.edges[0]).any() {
                continue;
            }
            let normal = self.normal(face);
            let [from, until] = [cell(low.max(crowd.edges[0])), cell(high.min(crowd.edges[1]))];
            for (y, z) in (from.z..=until.z).flat_map(|z| (from.y..=until.y).map(move |y| (y, z))) {
                let [first, last] = [ivec3(from.x, y, z), ivec3(until.x + 1, y, z)].map(key);
                let start = crowd.keys.partition_point(|(key, _)| *key < first);
                let row = crowd.keys[start..].iter().take_while(|(key, _)| *key < last);
                for index in start..start + row.count() {
                    let place = crowd.places[index];
                    if place.cmplt(low).any() || place.cmpgt(high).any() {
                        continue;
                    }
                    let hit = &mut hits[index];
                    let above = (place - corners[0]).dot(normal).abs();
                    if above > hit.far.min(reach) + EVEN {
                        continue;
                    }
                    let parts = closest(corners, place);
                    let away = place - mix(corners, parts);
                    let (far, lean) = (away.length(), away.dot(normal).abs());
                    if far < hit.far - EVEN || (far < hit.far + EVEN && lean > hit.lean) {
                        *hit = Hit {
                            far,
                            lean,
                            face,
                            parts,
                        };
                    }
                }
            }
        }
    }
}
