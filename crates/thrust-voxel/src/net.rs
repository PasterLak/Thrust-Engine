use crate::chunk::{CHUNK, Grain};
use thrust_asset::{Mesh, Vertex, encode_normal};
use thrust_core::math::{DVec3, IVec3, Vec3, ivec3};

pub(crate) const SPAN: usize = CHUNK as usize + 2;
const CELLS: usize = SPAN - 1;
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

struct Corner {
    place: Vec3,
    normal: Vec3,
    first: u32,
}

struct Twin {
    kind: u8,
    axis: u8,
    index: u32,
    next: u32,
}

struct Net<'a> {
    grains: &'a [Grain],
    size: f32,
    shift: Vec3,
    cells: Vec<u32>,
    corners: Vec<Corner>,
    twins: Vec<Twin>,
    parts: Vec<(u8, Mesh)>,
}

fn unit(axis: usize) -> IVec3 {
    IVec3::AXES[axis]
}

fn index(at: IVec3, side: usize) -> usize {
    at.x as usize + side * (at.y as usize + side * at.z as usize)
}

fn corner(number: usize) -> IVec3 {
    ivec3(number as i32 & 1, number as i32 >> 1 & 1, number as i32 >> 2)
}

pub(crate) fn net(grains: &[Grain], size: f32, corner: DVec3) -> Vec<(u8, Mesh)> {
    let solid = grains.iter().filter(|grain| grain.is_solid()).count();
    if solid == 0 || solid == grains.len() {
        return Vec::new();
    }
    let mut net = Net {
        grains,
        size,
        shift: corner.rem_euclid(DVec3::ONE).as_vec3(),
        cells: vec![NONE; CELLS * CELLS * CELLS],
        corners: Vec::new(),
        twins: Vec::new(),
        parts: Vec::new(),
    };
    net.find_corners();
    net.join();
    net.parts
}

impl Net<'_> {
    fn grain(&self, at: IVec3) -> Grain {
        self.grains[index(at, SPAN)]
    }

    fn find_corners(&mut self) {
        let cells = 0..CELLS as i32;
        for z in cells.clone() {
            for y in cells.clone() {
                for x in cells.clone() {
                    let at = ivec3(x, y, z);
                    if let Some((place, normal)) = self.crossing(at) {
                        self.cells[index(at, CELLS)] = self.corners.len() as u32;
                        self.corners.push(Corner {
                            place,
                            normal,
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
        let place = ((at - IVec3::ONE).as_vec3() + inside) * self.size;
        Some((place, slope.normalize_or(Vec3::Y)))
    }

    fn join(&mut self) {
        let edges = 1..=CHUNK;
        for z in edges.clone() {
            for y in edges.clone() {
                for x in edges.clone() {
                    let at = ivec3(x, y, z);
                    let near = self.grain(at);
                    for axis in 0..3 {
                        let far = self.grain(at + unit(axis));
                        if near.is_solid() != far.is_solid() {
                            self.quad(at, axis, near, far);
                        }
                    }
                }
            }
        }
    }

    fn quad(&mut self, at: IVec3, axis: usize, near: Grain, far: Grain) {
        let (u, v) = (unit((axis + 1) % 3), unit((axis + 2) % 3));
        let ring = [at - u - v, at - v, at, at - u];
        let mut ring = ring.map(|cell| self.cells[index(cell, CELLS)] as usize);
        let kind = if near.is_solid() {
            near.kind
        } else {
            ring.reverse();
            far.kind
        };
        let normal: Vec3 = ring.iter().map(|corner| self.corners[*corner].normal).sum();
        let flat = normal.abs();
        let side = if flat.y >= flat.x && flat.y >= flat.z {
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

    fn twin(&mut self, part: usize, corner: usize, kind: u8, axis: u8) -> u32 {
        let corner = &mut self.corners[corner];
        let mut next = corner.first;
        while let Some(twin) = self.twins.get(next as usize) {
            if twin.kind == kind && twin.axis == axis {
                return twin.index;
            }
            next = twin.next;
        }
        let vertices = &mut self.parts[part].1.vertices;
        let index = vertices.len() as u32;
        let across = corner.place + self.shift;
        vertices.push(Vertex {
            position: corner.place.to_array(),
            normal: encode_normal(corner.normal.to_array()),
            uv: match axis {
                0 => [across.z, across.y],
                1 => [across.x, across.z],
                _ => [across.x, across.y],
            },
        });
        self.twins.push(Twin {
            kind,
            axis,
            index,
            next: corner.first,
        });
        corner.first = self.twins.len() as u32 - 1;
        index
    }
}
