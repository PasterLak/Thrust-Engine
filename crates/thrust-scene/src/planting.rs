use crate::Roads;
use std::f32::consts::TAU;
use thrust_asset::{Mesh, Vertex, encode_normal};
use thrust_core::Random;
use thrust_core::math::{Affine3A, DVec2, Quat, Vec3, dvec2, vec3};

const PROBE: f64 = 0.5;
const REPEAT: f64 = 1024.0;

#[derive(Clone, Copy, Debug)]
pub struct Rule {
    pub seed: u64,
    pub spacing: f32,
    pub share: f32,
    pub steepness: [f32; 2],
    pub height: [f32; 2],
    pub from_road: [f32; 2],
    pub patch: f32,
    pub cover: f32,
    pub size: [f32; 2],
    pub lean: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Planted {
    pub at: Vec3,
    pub up: Vec3,
    pub turn: f32,
    pub size: f32,
    pub pick: u32,
}

impl Default for Rule {
    fn default() -> Self {
        Self {
            seed: 0,
            spacing: 4.0,
            share: 1.0,
            steepness: [0.0, f32::MAX],
            height: [f32::MIN, f32::MAX],
            from_road: [0.0, f32::MAX],
            patch: 40.0,
            cover: 1.0,
            size: [1.0, 1.0],
            lean: 0.0,
        }
    }
}

impl Planted {
    pub fn transform(&self) -> Affine3A {
        let turn = Quat::from_rotation_arc(Vec3::Y, self.up) * Quat::from_rotation_y(self.turn);
        Affine3A::from_scale_rotation_translation(Vec3::splat(self.size), turn, self.at)
    }
}

fn mix(seed: u64, [x, z]: [i64; 2]) -> u64 {
    let mut sum = seed ^ (x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    sum = (sum ^ (sum >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9) ^ z as u64;
    sum = (sum ^ (sum >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    sum ^ (sum >> 31)
}

pub fn rolling(seed: u64, at: DVec2) -> f64 {
    let cell = at.floor();
    let part = at - cell;
    let part = part * part * part * (part * (part * 6.0 - 15.0) + 10.0);
    let cell = [cell.x as i64, cell.y as i64];
    let corner = |x: i64, z: i64| (mix(seed, [cell[0] + x, cell[1] + z]) >> 11) as f64 / (1u64 << 53) as f64;
    let row = |z: i64| corner(0, z) + (corner(1, z) - corner(0, z)) * part.x;
    let (first, second) = (row(0), row(1));
    first + (second - first) * part.y
}

impl Rule {
    pub fn plant(
        &self,
        [corner, sides]: [DVec2; 2],
        ground: &impl Fn(DVec2) -> f64,
        roads: &Roads,
        planted: &mut Vec<Planted>,
    ) {
        let spacing = f64::from(self.spacing.max(0.05));
        let first = (corner / spacing).floor().as_i64vec2() - 1;
        let last = ((corner + sides) / spacing).floor().as_i64vec2() + 1;
        for z in first.y..=last.y {
            for x in first.x..=last.x {
                let mut random = Random::new(mix(self.seed, [x, z]));
                let chance = random.unit();
                let part = dvec2(f64::from(random.unit()), f64::from(random.unit())) * 0.7 + 0.15;
                let at = (dvec2(x as f64, z as f64) + part) * spacing;
                let inside = at.cmpge(corner).all() && at.cmplt(corner + sides).all();
                if inside && chance < self.share {
                    planted.extend(self.grow(at, corner, &mut random, ground, roads));
                }
            }
        }
    }

    fn grow(
        &self,
        at: DVec2,
        corner: DVec2,
        random: &mut Random,
        ground: &impl Fn(DVec2) -> f64,
        roads: &Roads,
    ) -> Option<Planted> {
        if self.cover < 1.0 {
            let patch = rolling(self.seed ^ 0x5eed, at / f64::from(self.patch.max(0.1)));
            let edge = f64::from(random.unit() - 0.5) * 0.1;
            (patch + edge < f64::from(self.cover)).then_some(())?;
        }
        let within = |value: f32, [low, high]: [f32; 2]| (low..=high).contains(&value);
        within(roads.away(at), self.from_road).then_some(())?;
        let height = ground(at) as f32;
        within(height, self.height).then_some(())?;
        let up = upright(at, PROBE, ground);
        let steep = up.x.hypot(up.z) / up.y;
        within(steep, self.steepness).then_some(())?;
        let place = (at - corner).as_vec2();
        Some(Planted {
            at: vec3(place.x, height, place.y),
            up: Vec3::Y.lerp(up, self.lean).normalize(),
            turn: random.unit() * TAU,
            size: self.size[0] + (self.size[1] - self.size[0]) * random.unit(),
            pick: (random.unit() * 65536.0) as u32,
        })
    }
}

fn upright(at: DVec2, step: f64, ground: &impl Fn(DVec2) -> f64) -> Vec3 {
    let slope = |way: DVec2| ((ground(at + way) - ground(at - way)) / (2.0 * step)) as f32;
    vec3(-slope(dvec2(step, 0.0)), 1.0, -slope(dvec2(0.0, step))).normalize()
}

pub fn turf(corner: DVec2, side: f64, cells: u32, skirt: f32, ground: &impl Fn(DVec2) -> f64) -> Mesh {
    let step = side / f64::from(cells);
    let row = cells + 3;
    let shift = dvec2(corner.x.rem_euclid(REPEAT), corner.y.rem_euclid(REPEAT));
    let mut mesh = Mesh::default();
    mesh.vertices.reserve((row * row) as usize);
    mesh.indices.reserve(((row - 1) * (row - 1) * 6) as usize);
    for z in 0..row {
        for x in 0..row {
            let grid = [x, z].map(|index| index.clamp(1, cells + 1) - 1);
            let edge = [x, z].iter().any(|index| *index == 0 || *index == row - 1);
            let local = dvec2(f64::from(grid[0]), f64::from(grid[1])) * step;
            let height = ground(corner + local) as f32 - if edge { skirt } else { 0.0 };
            let place = local.as_vec2();
            mesh.vertices.push(Vertex {
                position: [place.x, height, place.y],
                normal: encode_normal(upright(corner + local, step * 0.5, ground).to_array()),
                uv: (shift + local).as_vec2().to_array(),
            });
        }
    }
    for z in 0..row - 1 {
        for x in 0..row - 1 {
            let first = z * row + x;
            let below = first + row;
            mesh.indices
                .extend([first, below, first + 1, first + 1, below, below + 1]);
        }
    }
    mesh
}
