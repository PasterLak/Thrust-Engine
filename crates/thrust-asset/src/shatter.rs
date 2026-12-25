use crate::mesh::{Mesh, Vertex, decode_normal, encode_normal};
use thrust_core::Random;
use thrust_core::math::{Vec2, Vec3, vec2, vec3};

const NEAR: f32 = 1e-5;

#[derive(Clone, Default)]
pub struct Shard {
    pub outside: Mesh,
    pub inside: Mesh,
    pub center: Vec3,
    pub volume: f32,
    pub corners: Vec<Vec3>,
    pub bonds: Vec<Bond>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bond {
    pub shard: usize,
    pub area: f32,
    pub middle: Vec3,
}

#[derive(Clone, Copy)]
struct Corner {
    place: Vec3,
    normal: Vec3,
    uv: Vec2,
}

#[derive(Clone)]
struct Face {
    corners: Vec<Corner>,
    beside: Option<usize>,
}

impl Corner {
    fn toward(&self, other: &Self, share: f32) -> Self {
        Self {
            place: self.place.lerp(other.place, share),
            normal: self.normal.lerp(other.normal, share),
            uv: self.uv.lerp(other.uv, share),
        }
    }
}

impl Face {
    fn triangles(&self) -> impl Iterator<Item = [Vec3; 3]> {
        let first = self.corners[0].place;
        let pairs = self.corners[1..].windows(2);
        pairs.map(move |pair| [first, pair[0].place, pair[1].place])
    }

    fn area(&self) -> (f32, Vec3) {
        let (mut area, mut sum) = (0.0, Vec3::ZERO);
        for [a, b, c] in self.triangles() {
            let part = (b - a).cross(c - a).length() * 0.5;
            area += part;
            sum += (a + b + c) / 3.0 * part;
        }
        (area, sum / area.max(1e-12))
    }

    fn cut(&self, normal: Vec3, limit: f32, crossings: &mut Vec<Vec3>) -> Option<Self> {
        let over = |corner: &Corner| corner.place.dot(normal) - limit;
        if self.corners.iter().all(|corner| over(corner) <= NEAR) {
            crossings.extend(
                self.corners
                    .iter()
                    .filter(|corner| over(corner) > -NEAR)
                    .map(|corner| corner.place),
            );
            return Some(self.clone());
        }
        let mut kept = Vec::with_capacity(self.corners.len() + 1);
        for (index, here) in self.corners.iter().enumerate() {
            let next = &self.corners[(index + 1) % self.corners.len()];
            let (a, b) = (over(here), over(next));
            if a <= 0.0 {
                kept.push(*here);
            }
            if (a <= 0.0) != (b <= 0.0) {
                let middle = here.toward(next, a / (a - b));
                crossings.push(middle.place);
                kept.push(middle);
            }
        }
        (kept.len() > 2).then_some(Self {
            corners: kept,
            beside: self.beside,
        })
    }

    fn cap(mut points: Vec<Vec3>, normal: Vec3, beside: usize) -> Option<Self> {
        let side = normal.any_orthonormal_vector();
        let other = normal.cross(side);
        let middle = points.iter().sum::<Vec3>() / points.len().max(1) as f32;
        let angle = |point: &Vec3| (*point - middle).dot(other).atan2((*point - middle).dot(side));
        points.sort_unstable_by(|a, b| angle(a).total_cmp(&angle(b)));
        points.dedup_by(|a, b| a.distance_squared(*b) < NEAR * NEAR * 4.0);
        if points.len() > 2 && points[0].distance_squared(points[points.len() - 1]) < NEAR * NEAR * 4.0 {
            points.pop();
        }
        let corner = |place: &Vec3| Corner {
            place: *place,
            normal,
            uv: vec2(place.dot(side), place.dot(other)),
        };
        (points.len() > 2).then(|| Self {
            corners: points.iter().map(corner).collect(),
            beside: Some(beside),
        })
    }
}

fn faces(mesh: &Mesh) -> Vec<Face> {
    let corner = |index: &u32| {
        let vertex = &mesh.vertices[*index as usize];
        Corner {
            place: Vec3::from_array(vertex.position),
            normal: Vec3::from_array(decode_normal(vertex.normal)),
            uv: Vec2::from_array(vertex.uv),
        }
    };
    let triangles = mesh.indices.as_chunks::<3>().0.iter();
    triangles
        .map(|corners| Face {
            corners: corners.iter().map(corner).collect(),
            beside: None,
        })
        .collect()
}

fn cell(whole: &[Face], seeds: &[Vec3], index: usize) -> Vec<Face> {
    let seed = seeds[index];
    let mut others: Vec<_> = (0..seeds.len()).filter(|other| *other != index).collect();
    others.sort_unstable_by(|a, b| {
        let away = |other: &usize| seeds[*other].distance_squared(seed);
        away(a).total_cmp(&away(b))
    });
    let mut faces = whole.to_vec();
    for other in others {
        let way = seeds[other] - seed;
        let distance = way.length();
        if distance < NEAR {
            continue;
        }
        let corners = faces.iter().flat_map(|face| &face.corners);
        let farthest = corners.map(|corner| corner.place.distance_squared(seed));
        if distance * 0.5 > farthest.fold(0.0, f32::max).sqrt() {
            break;
        }
        let normal = way / distance;
        let limit = (seed + way * 0.5).dot(normal);
        let mut crossings = Vec::new();
        let reaches = |face: &Face| {
            let mut corners = face.corners.iter();
            corners.any(|corner| corner.place.dot(normal) > limit + NEAR)
        };
        if !faces.iter().any(reaches) {
            continue;
        }
        faces = faces
            .iter()
            .filter_map(|face| face.cut(normal, limit, &mut crossings))
            .collect();
        faces.extend(Face::cap(crossings, normal, other));
    }
    faces
}

fn add(mesh: &mut Mesh, face: &Face, center: Vec3) {
    let base = mesh.vertices.len() as u32;
    mesh.vertices.extend(face.corners.iter().map(|corner| Vertex {
        position: (corner.place - center).to_array(),
        normal: encode_normal(corner.normal.normalize_or(Vec3::Y).to_array()),
        uv: corner.uv.to_array(),
    }));
    let last = face.corners.len() as u32 - 1;
    mesh.indices
        .extend((1..last).flat_map(|index| [base, base + index, base + index + 1]));
}

fn shard(faces: &[Face]) -> Option<Shard> {
    let inner = faces.first()?.corners.first()?.place;
    let (mut volume, mut sum) = (0.0, Vec3::ZERO);
    for [a, b, c] in faces.iter().flat_map(Face::triangles) {
        let part = (a - inner).dot((b - inner).cross(c - inner)) / 6.0;
        volume += part;
        sum += (a + b + c + inner) * 0.25 * part;
    }
    if volume < 1e-9 {
        return None;
    }
    let mut shard = Shard {
        center: sum / volume,
        volume,
        ..Shard::default()
    };
    for face in faces {
        let mesh = match face.beside {
            None => &mut shard.outside,
            Some(_) => &mut shard.inside,
        };
        add(mesh, face, shard.center);
        if let Some(other) = face.beside {
            let (area, middle) = face.area();
            shard.bonds.push(Bond {
                shard: other,
                area,
                middle,
            });
        }
        for corner in &face.corners {
            let place = corner.place - shard.center;
            let known = |other: &Vec3| other.distance_squared(place) < NEAR * NEAR * 4.0;
            if !shard.corners.iter().any(known) {
                shard.corners.push(place);
            }
        }
    }
    Some(shard)
}

pub fn shatter(convex: &Mesh, seeds: &[Vec3]) -> Vec<Shard> {
    let whole = faces(convex);
    let found: Vec<_> = (0..seeds.len())
        .map(|index| shard(&cell(&whole, seeds, index)))
        .collect();
    let mut names = vec![usize::MAX; seeds.len()];
    for (name, index) in (0..seeds.len())
        .filter(|index| found[*index].is_some())
        .enumerate()
    {
        names[index] = name;
    }
    let mut shards: Vec<_> = found.into_iter().flatten().collect();
    for shard in &mut shards {
        shard
            .bonds
            .retain(|bond| names[bond.shard] != usize::MAX && bond.area > 1e-8);
        for bond in &mut shard.bonds {
            bond.shard = names[bond.shard];
        }
    }
    shards
}

pub fn seeds(convex: &Mesh, count: usize, focus: Option<(Vec3, f32)>, seed: u64) -> Vec<Vec3> {
    let places = || {
        convex
            .vertices
            .iter()
            .map(|vertex| Vec3::from_array(vertex.position))
    };
    let low = places().fold(Vec3::splat(f32::MAX), Vec3::min);
    let high = places().fold(Vec3::splat(f32::MIN), Vec3::max);
    let mut random = Random::new(seed);
    let mut share = || vec3(random.unit(), random.unit(), random.unit());
    let place = |index: usize| match focus {
        Some((middle, reach)) if index.is_multiple_of(2) => {
            let way = share() * 2.0 - 1.0;
            (middle + way * way.length() * reach).clamp(low, high)
        }
        _ => low + (high - low) * share(),
    };
    (0..count).map(place).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(half: Vec3) -> Mesh {
        let mut mesh = Mesh::default();
        for axis in 0..3 {
            for side in [-1.0, 1.0] {
                let mut normal = Vec3::ZERO;
                normal[axis] = side;
                let across = vec3(normal.y, normal.z, normal.x);
                let along = normal.cross(across);
                let corner = |a: f32, b: f32| ((normal + across * a + along * b) * half).to_array();
                let corners = [
                    corner(-1.0, -1.0),
                    corner(1.0, -1.0),
                    corner(1.0, 1.0),
                    corner(-1.0, 1.0),
                ];
                mesh.quad(corners, [[0.0; 2]; 4], normal.to_array());
            }
        }
        mesh
    }

    #[test]
    fn shards_fill_the_whole_and_know_their_neighbours() {
        let half = vec3(1.5, 1.0, 0.1);
        let wall = block(half);
        for (seed, count) in [(1, 2), (2, 12), (3, 60)] {
            let shards = shatter(&wall, &seeds(&wall, count, Some((Vec3::ZERO, 0.8)), seed));
            assert!(shards.len() > count / 2);
            let volume: f32 = shards.iter().map(|shard| shard.volume).sum();
            assert!((volume - 1.2).abs() < 1e-3, "{volume}");
            for (index, shard) in shards.iter().enumerate() {
                assert!(!shard.bonds.is_empty());
                assert!(shard.corners.len() >= 4);
                for bond in &shard.bonds {
                    let back = shards[bond.shard].bonds.iter().find(|back| back.shard == index);
                    let back = back.expect("a bond has two sides");
                    assert!((back.area - bond.area).abs() < 1e-3);
                    assert!(back.middle.distance(bond.middle) < 1e-2);
                }
                for mesh in [&shard.outside, &shard.inside] {
                    for corners in mesh.indices.as_chunks::<3>().0 {
                        let [a, b, c] = [0, 1, 2]
                            .map(|corner| Vec3::from_array(mesh.vertices[corners[corner] as usize].position));
                        let normal = (b - a).cross(c - a);
                        assert!(normal.length() < 1e-6 || normal.dot(a) > -1e-6);
                    }
                }
            }
        }
    }

    #[test]
    fn one_seed_gives_the_whole_back() {
        let wall = block(Vec3::splat(0.5));
        let shards = shatter(&wall, &[Vec3::ZERO]);
        assert_eq!(shards.len(), 1);
        assert_eq!(shards[0].outside.triangle_count(), 12);
        assert!(shards[0].inside.indices.is_empty() && shards[0].bonds.is_empty());
        assert!((shards[0].volume - 1.0).abs() < 1e-5);
    }
}
