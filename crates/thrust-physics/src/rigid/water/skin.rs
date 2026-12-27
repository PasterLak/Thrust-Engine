use std::ops::Range;
use thrust_core::math::{UVec3, Vec3, uvec3};

const MOST_NODES: usize = 1 << 21;
const AROUND: f32 = 2.0;
const ROUND: f32 = 0.55;
const NONE: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkinDesc {
    pub low: Vec3,
    pub high: Vec3,
    pub cell: f32,
    pub spacing: f32,
    pub quads: usize,
}

#[derive(Clone)]
pub struct Skin {
    desc: SkinDesc,
    count: UVec3,
    sums: Vec<[f32; 4]>,
    field: Vec<f32>,
    names: Vec<u32>,
    corners: Vec<[Vec3; 2]>,
    quads: Vec<[u32; 4]>,
}

impl Skin {
    pub fn new(desc: &SkinDesc) -> Option<Self> {
        let count = ((desc.high - desc.low) / desc.cell)
            .ceil()
            .max(Vec3::ONE)
            .as_uvec3()
            + 1;
        let nodes = count.as_vec3().element_product();
        (nodes <= MOST_NODES as f32).then(|| Self {
            desc: *desc,
            count,
            sums: vec![[0.0; 4]; nodes as usize],
            field: vec![0.0; nodes as usize],
            names: vec![NONE; nodes as usize],
            corners: Vec::with_capacity(desc.quads + desc.quads / 4),
            quads: Vec::with_capacity(desc.quads),
        })
    }

    fn index(&self, node: UVec3) -> usize {
        ((node.z * self.count.y + node.y) * self.count.x + node.x) as usize
    }

    fn rows(&self, [low, high]: [UVec3; 2]) -> impl Iterator<Item = Range<usize>> + use<> {
        let (wide, tall) = (self.count.x, self.count.y);
        let rows = (low.z..=high.z).flat_map(move |z| (low.y..=high.y).map(move |y| (z * tall + y) * wide));
        rows.map(move |row| (row + low.x) as usize..(row + high.x) as usize + 1)
    }

    fn area(&self, drops: impl Iterator<Item = Vec3>) -> Option<[UVec3; 2]> {
        let edges = [Vec3::INFINITY, Vec3::NEG_INFINITY];
        let [low, high] = drops.fold(edges, |[low, high], drop| [low.min(drop), high.max(drop)]);
        let reach = self.desc.spacing * AROUND;
        let most = self.count.as_vec3() - 1.0;
        let low = ((low - reach - self.desc.low) / self.desc.cell)
            .floor()
            .max(Vec3::ZERO);
        let high = ((high + reach - self.desc.low) / self.desc.cell).ceil().min(most);
        low.cmplt(high).all().then(|| [low.as_uvec3(), high.as_uvec3()])
    }

    fn gather(&mut self, drops: impl Iterator<Item = Vec3>, area: [UVec3; 2]) {
        for row in self.rows(area) {
            self.sums[row.clone()].fill([0.0; 4]);
            self.names[row].fill(NONE);
        }
        let (cell, reach) = (self.desc.cell, self.desc.spacing * AROUND);
        let most = self.count.as_vec3() - 1.0;
        for drop in drops {
            let place = drop - self.desc.low;
            let first = ((place - reach) / cell).ceil().max(Vec3::ZERO);
            let last = ((place + reach) / cell).floor().min(most);
            if first.cmpgt(last).any() {
                continue;
            }
            let (first, last) = (first.as_uvec3(), last.as_uvec3());
            for z in first.z..=last.z {
                for y in first.y..=last.y {
                    let start = self.index(uvec3(first.x, y, z));
                    let row = &mut self.sums[start..=start + (last.x - first.x) as usize];
                    for (x, sum) in (first.x..).zip(row) {
                        let away = uvec3(x, y, z).as_vec3() * cell - place;
                        let left = 1.0 - away.length_squared() / (reach * reach);
                        if left > 0.0 {
                            let weight = left * left * left;
                            let own = [away.x, away.y, away.z, 1.0];
                            for (sum, own) in sum.iter_mut().zip(own) {
                                *sum += own * weight;
                            }
                        }
                    }
                }
            }
        }
        let radius = self.desc.spacing * ROUND;
        for row in self.rows(area) {
            for (field, sum) in self.field[row.clone()].iter_mut().zip(&self.sums[row]) {
                let [x, y, z, weight] = *sum;
                *field = if weight > 1e-4 {
                    Vec3::new(x, y, z).length() / weight - radius
                } else {
                    radius
                };
            }
        }
    }

    fn corner(&self, cell: UVec3) -> Option<[Vec3; 2]> {
        let base = self.index(cell);
        let steps = [1, self.count.x as usize, (self.count.x * self.count.y) as usize];
        let at = |corner: usize| {
            let near = steps.iter().enumerate();
            let own: usize = near.map(|(axis, step)| (corner >> axis & 1) * step).sum();
            self.field[base + own]
        };
        let levels: [f32; 8] = std::array::from_fn(at);
        let inside = levels.iter().filter(|level| **level < 0.0).count();
        if inside == 0 || inside == 8 {
            return None;
        }
        let side = |corner: usize| Vec3::from_array(std::array::from_fn(|axis| (corner >> axis & 1) as f32));
        let (mut sum, mut crossed, mut way) = (Vec3::ZERO, 0.0, Vec3::ZERO);
        for axis in 0..3 {
            for from in (0..8).filter(|corner| corner >> axis & 1 == 0) {
                let to = from | 1 << axis;
                let (one, two) = (levels[from], levels[to]);
                way[axis] += two - one;
                if (one < 0.0) != (two < 0.0) {
                    sum += side(from).lerp(side(to), one / (one - two));
                    crossed += 1.0;
                }
            }
        }
        let place = self.desc.low + (cell.as_vec3() + sum / crossed) * self.desc.cell;
        Some([place, way.normalize_or(Vec3::Y)])
    }

    pub fn wrap(&mut self, drops: impl Iterator<Item = Vec3> + Clone) -> usize {
        self.corners.clear();
        self.quads.clear();
        let Some(area) = self.area(drops.clone()) else {
            return 0;
        };
        self.gather(drops, area);
        let [low, high] = area;
        for z in low.z..high.z {
            for y in low.y..high.y {
                for x in low.x..high.x {
                    let cell = uvec3(x, y, z);
                    if let Some(corner) = self.corner(cell)
                        && self.corners.len() < self.corners.capacity()
                    {
                        let index = self.index(cell);
                        self.names[index] = self.corners.len() as u32;
                        self.corners.push(corner);
                    }
                }
            }
        }
        let steps = [1, self.count.x as usize, (self.count.x * self.count.y) as usize];
        for z in low.z + 1..high.z {
            for y in low.y + 1..high.y {
                for x in low.x + 1..high.x {
                    let node = self.index(uvec3(x, y, z));
                    let own = self.field[node] < 0.0;
                    for axis in 0..3 {
                        if own == (self.field[node + steps[axis]] < 0.0) {
                            continue;
                        }
                        let [across, along] = [steps[(axis + 1) % 3], steps[(axis + 2) % 3]];
                        let around = [node - across - along, node - along, node, node - across];
                        let mut quad = around.map(|cell| self.names[cell]);
                        if !own {
                            quad.reverse();
                        }
                        if !quad.contains(&NONE) && self.quads.len() < self.quads.capacity() {
                            self.quads.push(quad);
                        }
                    }
                }
            }
        }
        self.quads.len()
    }

    pub fn quads(&self) -> impl ExactSizeIterator<Item = [[Vec3; 2]; 4]> + '_ {
        self.quads
            .iter()
            .map(|quad| quad.map(|corner| self.corners[corner as usize]))
    }

    pub fn volume(&self) -> f32 {
        let part = |quad: [[Vec3; 2]; 4]| {
            let [a, b, c, d] = quad.map(|corner| corner[0] - self.desc.low);
            a.dot(b.cross(c)) + a.dot(c.cross(d))
        };
        self.quads().map(part).sum::<f32>() / 6.0
    }
}
