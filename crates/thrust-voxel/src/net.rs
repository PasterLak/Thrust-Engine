use crate::chunk::Grain;
use thrust_asset::{Mesh, Vertex, encode_normal};
use thrust_core::math::{DVec3, IVec3, Vec3, ivec3};

const DROP: f32 = 0.75;
const LAYERS: u8 = 8;
const MOST: u32 = 63;
const NONE: u32 = u32::MAX;
const EDGES: [[usize; 2]; 12] = [
    [0, 1],
    [2, 3],
    [4, 5],
    [6, 7],
    [0, 2],
    [1, 3],
    [4, 6],
    [5, 7],
    [0, 4],
    [1, 5],
    [2, 6],
    [3, 7],
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    #[default]
    Separate,
    Layered,
}

pub(crate) struct Grid<'a> {
    pub grains: &'a [Grain],
    pub span: IVec3,
    pub margin: i32,
    pub size: f32,
    pub corner: DVec3,
    pub look: Look,
    pub finer: Option<&'a dyn Fn(Vec3, Vec3) -> u8>,
}

pub(crate) type Parts = (Vec<(u8, Mesh)>, Vec<usize>);

struct Corner {
    place: Vec3,
    normal: Vec3,
    at: IVec3,
    first: u32,
}

struct Twin {
    kind: u8,
    axis: u8,
    index: u32,
    next: u32,
}

struct Net<'a> {
    grid: &'a Grid<'a>,
    room: IVec3,
    shift: Vec3,
    cells: Vec<u32>,
    corners: Vec<Corner>,
    twins: Vec<Twin>,
    parts: Vec<(u8, Mesh)>,
}

fn unit(axis: usize) -> IVec3 {
    IVec3::AXES[axis]
}

fn index(at: IVec3, span: IVec3) -> usize {
    (at.x + span.x * (at.y + span.y * at.z)) as usize
}

fn corner(number: usize) -> IVec3 {
    ivec3(number as i32 & 1, number as i32 >> 1 & 1, number as i32 >> 2)
}

pub(crate) fn net(grid: &Grid<'_>) -> Parts {
    let solid = grid.grains.iter().filter(|grain| grain.is_solid()).count();
    if solid == 0 || solid == grid.grains.len() {
        return Parts::default();
    }
    let room = grid.span - 1;
    let mut net = Net {
        grid,
        room,
        shift: grid.corner.rem_euclid(DVec3::ONE).as_vec3(),
        cells: vec![NONE; room.element_product() as usize],
        corners: Vec::new(),
        twins: Vec::new(),
        parts: Vec::new(),
    };
    net.find_corners();
    net.join(false);
    let mut cores: Vec<_> = net.parts.iter().map(|(_, mesh)| mesh.indices.len()).collect();
    if grid.margin > 0 {
        net.join(true);
        cores.resize(net.parts.len(), 0);
    }
    (net.parts, cores)
}

impl Net<'_> {
    fn grain(&self, at: IVec3) -> Grain {
        self.grid.grains[index(at, self.grid.span)]
    }

    fn is_inner(&self, at: IVec3, first: i32) -> bool {
        let margin = self.grid.margin;
        at.cmpge(IVec3::splat(margin + first)).all() && at.cmplt(self.room - margin).all()
    }

    fn find_corners(&mut self) {
        let room = self.room;
        let mut solid = vec![0u8; self.grid.span.x as usize];
        for z in 0..room.z {
            for y in 0..room.y {
                let rows = [
                    ivec3(0, y, z),
                    ivec3(0, y + 1, z),
                    ivec3(0, y, z + 1),
                    ivec3(0, y + 1, z + 1),
                ];
                let rows = rows.map(|row| &self.grid.grains[index(row, self.grid.span)..][..solid.len()]);
                let [a, b, c, d] = rows;
                for (x, solid) in solid.iter_mut().enumerate() {
                    *solid = [a[x], b[x], c[x], d[x]]
                        .map(|grain| u8::from(grain.is_solid()))
                        .iter()
                        .sum();
                }
                for x in 0..room.x {
                    if matches!(solid[x as usize] + solid[x as usize + 1], 0 | 8) {
                        continue;
                    }
                    let at = ivec3(x, y, z);
                    if let Some((place, normal)) = self.crossing(at) {
                        self.cells[index(at, room)] = self.corners.len() as u32;
                        let drop = if self.is_inner(at, 0) { 0.0 } else { DROP };
                        self.corners.push(Corner {
                            place: place - normal * drop * self.grid.size,
                            normal,
                            at,
                            first: NONE,
                        });
                    }
                }
            }
        }
    }

    fn crossing(&self, at: IVec3) -> Option<(Vec3, Vec3)> {
        let depths: [f32; 8] = std::array::from_fn(|number| self.grain(at + corner(number)).voxels());
        let solid = depths.iter().filter(|depth| **depth < 0.0).count();
        if solid == 0 || solid == 8 {
            return None;
        }
        let (mut sum, mut count) = (Vec3::ZERO, 0.0);
        for [a, b] in EDGES {
            if (depths[a] < 0.0) != (depths[b] < 0.0) {
                let part = depths[a] / (depths[a] - depths[b]);
                sum += corner(a).as_vec3().lerp(corner(b).as_vec3(), part);
                count += 1.0;
            }
        }
        let inside = sum / count;
        let mut slope = Vec3::ZERO;
        for (number, depth) in depths.iter().enumerate() {
            let weight = Vec3::ONE - (corner(number).as_vec3() - inside).abs();
            let sign = corner(number).as_vec3() * 2.0 - 1.0;
            slope += sign * *depth * Vec3::new(weight.y * weight.z, weight.x * weight.z, weight.x * weight.y);
        }
        let place = ((at - 1 - self.grid.margin).as_vec3() + inside) * self.grid.size;
        Some((place, slope.normalize_or(Vec3::Y)))
    }

    fn join(&mut self, outer: bool) {
        for number in 0..self.corners.len() {
            let at = self.corners[number].at;
            if at.min_element() > 0 && self.is_inner(at, 1) != outer {
                self.join_at(at);
            }
        }
    }

    fn join_at(&mut self, at: IVec3) {
        let near = self.grain(at);
        for axis in 0..3 {
            let far = self.grain(at + unit(axis));
            if near.is_solid() != far.is_solid() {
                self.quad(at, axis, near, far);
            }
        }
    }

    fn quad(&mut self, at: IVec3, axis: usize, near: Grain, far: Grain) {
        let (u, v) = (unit((axis + 1) % 3), unit((axis + 2) % 3));
        let ring = [at - u - v, at - v, at, at - u];
        let mut ring = ring.map(|cell| self.cells[index(cell, self.room)] as usize);
        let kind = if near.is_solid() {
            near.kind
        } else {
            ring.reverse();
            far.kind
        };
        let normal: Vec3 = ring.iter().map(|corner| self.corners[*corner].normal).sum();
        let kind = match self.grid.finer {
            Some(finer) => {
                let places: Vec3 = ring.iter().map(|corner| self.corners[*corner].place).sum();
                finer(places * 0.25, normal.normalize_or(Vec3::Y))
            }
            None => kind,
        };
        let (kind, layered) = match self.grid.look {
            Look::Separate => (kind, false),
            Look::Layered => (kind / LAYERS, true),
        };
        let flat = normal.abs();
        let side = if layered {
            0
        } else if flat.y >= flat.x && flat.y >= flat.z {
            1
        } else {
            u8::from(flat.z > flat.x) * 2
        };
        let part = self.part(kind);
        let points = ring.map(|corner| self.corners[corner].place);
        let ring = ring.map(|corner| self.twin(part, corner, kind, side));
        let across = [
            points[0].distance_squared(points[2]),
            points[1].distance_squared(points[3]),
        ];
        let [a, b, c, d] = ring;
        let triangles = if across[0] <= across[1] {
            [a, b, c, a, c, d]
        } else {
            [b, c, d, b, d, a]
        };
        self.parts[part].1.indices.extend(triangles);
    }

    fn part(&mut self, kind: u8) -> usize {
        self.parts
            .iter()
            .position(|(known, _)| *known == kind)
            .unwrap_or_else(|| {
                self.parts.push((kind, Mesh::default()));
                self.parts.len() - 1
            })
    }

    fn twin(&mut self, part: usize, number: usize, kind: u8, axis: u8) -> u32 {
        let corner = &self.corners[number];
        let mut next = corner.first;
        while let Some(twin) = self.twins.get(next as usize) {
            if twin.kind == kind && twin.axis == axis {
                return twin.index;
            }
            next = twin.next;
        }
        let across = corner.place + self.shift;
        let (place, normal, at) = (corner.place, corner.normal, corner.at);
        let uv = match (self.grid.look, axis) {
            (Look::Layered, _) => self.shares(at, place, normal, kind),
            (_, 0) => [across.z, across.y],
            (_, 1) => [across.x, across.z],
            _ => [across.x, across.y],
        };
        let vertices = &mut self.parts[part].1.vertices;
        let index = vertices.len() as u32;
        vertices.push(Vertex {
            position: place.to_array(),
            normal: encode_normal(normal.to_array()),
            uv,
        });
        self.twins.push(Twin {
            kind,
            axis,
            index,
            next: self.corners[number].first,
        });
        self.corners[number].first = self.twins.len() as u32 - 1;
        index
    }

    fn shares(&self, at: IVec3, place: Vec3, normal: Vec3, group: u8) -> [f32; 2] {
        let mut counts = [0u32; LAYERS as usize];
        if let Some(finer) = self.grid.finer {
            let kind = finer(place, normal);
            counts[usize::from(kind % LAYERS)] = 1;
            return Self::words(&counts);
        }
        for number in 0..8 {
            let grain = self.grain(at + corner(number));
            if grain.is_solid() && grain.kind / LAYERS == group {
                counts[usize::from(grain.kind % LAYERS)] += 1;
            }
        }
        Self::words(&counts)
    }

    fn words(counts: &[u32; LAYERS as usize]) -> [f32; 2] {
        let sum = counts.iter().sum::<u32>().max(1);
        let word = |counts: &[u32]| {
            let shares = counts.iter().enumerate();
            shares.fold(0, |word, (place, count)| {
                word | (((count * MOST + sum / 2) / sum) << (place * 6))
            }) as f32
        };
        [word(&counts[..4]), word(&counts[4..])]
    }
}
