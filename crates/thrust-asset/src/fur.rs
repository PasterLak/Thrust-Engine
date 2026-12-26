use crate::mesh::{Mesh, Vertex, decode_normal, encode_normal};
use std::f32::consts::TAU;
use thrust_core::Random;
use thrust_core::math::{Vec3, vec3};

const MOST_STRANDS: usize = 400_000;
const MOST_JOINTS: u32 = 12;

#[derive(Clone, Copy, Debug)]
pub struct Fur {
    pub seed: u64,
    pub density: f32,
    pub length: [f32; 2],
    pub thickness: f32,
    pub joints: u32,
    pub comb: [f32; 3],
    pub curl: f32,
    pub turns: f32,
    pub clump: f32,
}

impl Default for Fur {
    fn default() -> Self {
        Self {
            seed: 1,
            density: 20_000.0,
            length: [0.03, 0.05],
            thickness: 0.0008,
            joints: 3,
            comb: [0.0, -0.4, 0.0],
            curl: 0.0,
            turns: 0.0,
            clump: 0.0,
        }
    }
}

struct Root {
    position: Vec3,
    normal: Vec3,
}

fn root(skin: &Mesh, corners: &[u32; 3], random: &mut Random) -> Root {
    let (mut a, mut b) = (random.unit(), random.unit());
    if a + b > 1.0 {
        (a, b) = (1.0 - a, 1.0 - b);
    }
    let shares = [1.0 - a - b, a, b];
    let mut found = Root {
        position: Vec3::ZERO,
        normal: Vec3::ZERO,
    };
    for (corner, share) in corners.iter().zip(shares) {
        let vertex = &skin.vertices[*corner as usize];
        found.position += Vec3::from(vertex.position) * share;
        found.normal += Vec3::from(decode_normal(vertex.normal)) * share;
    }
    found.normal = found.normal.normalize_or(Vec3::Y);
    found
}

impl Fur {
    pub fn grow(&self, skin: &Mesh, cover: impl Fn(Vec3) -> f32) -> Mesh {
        let mut random = Random::new(self.seed);
        let mut result = Mesh::default();
        let mut owed = 0.0;
        let mut strands = 0;
        for corners in skin.indices.as_chunks::<3>().0 {
            let [a, b, c] = corners.map(|corner| Vec3::from(skin.vertices[corner as usize].position));
            owed += (b - a).cross(c - a).length() * 0.5 * self.density;
            while owed >= 1.0 && strands < MOST_STRANDS {
                owed -= 1.0;
                let root = root(skin, corners, &mut random);
                let share = cover(root.position);
                if random.unit() < share {
                    strands += 1;
                    self.strand(&mut result, &root, share.min(1.0), &mut random);
                }
            }
        }
        result
    }

    pub(crate) fn joint_count(&self) -> usize {
        self.joints.clamp(1, MOST_JOINTS) as usize
    }

    fn strand(&self, result: &mut Mesh, root: &Root, share: f32, random: &mut Random) {
        let joints = self.joint_count() as u32;
        let length = random.range(self.length[0], self.length[1]) * (0.4 + 0.6 * share);
        let stray = vec3(
            random.range(-1.0, 1.0),
            random.range(-1.0, 1.0),
            random.range(-1.0, 1.0),
        );
        let rise = (root.normal + stray * 0.25).normalize_or(root.normal);
        let comb = Vec3::from(self.comb);
        let swept = comb - root.normal * comb.dot(root.normal).min(0.0);
        let side = root.normal.any_orthonormal_vector();
        let other = root.normal.cross(side);
        let phase = random.range(0.0, TAU);
        let facing = random.range(0.0, TAU);
        let across = side * facing.cos() + other * facing.sin();
        let tone = random.unit();
        let cell = (self.length[1] * 0.5).max(1e-4);
        let center = ((root.position / cell).floor() + 0.5) * cell + root.normal * length;
        let place = |along: f32| {
            let turn = phase + along * self.turns * TAU;
            let wave = (side * (turn.cos() - phase.cos()) + other * (turn.sin() - phase.sin())) * self.curl;
            let free = root.position + rise * (along * length) + swept * (along * along * length) + wave;
            free.lerp(center, self.clump * along * along)
        };
        let base = result.vertices.len() as u32;
        for joint in 0..=joints {
            let along = joint as f32 / joints as f32;
            let p = place(along);
            let ahead = place(along + 0.05) - place(along - 0.05);
            let ahead = ahead.normalize_or(rise);
            let wide = across - ahead * across.dot(ahead);
            let wide = wide.normalize_or(side) * (self.thickness * 0.5);
            let normal =
                (root.normal + (rise - ahead * rise.dot(ahead)) * 0.4 + stray * 0.15).normalize_or(rise);
            let normal = encode_normal(normal.to_array());
            let uv = [along, tone];
            let mut put = |position: Vec3| {
                result.vertices.push(Vertex {
                    position: position.to_array(),
                    normal,
                    uv,
                });
            };
            if joint == joints {
                put(p);
            } else {
                let taper = 1.0 - 0.6 * along * along;
                put(p - wide * taper);
                put(p + wide * taper);
            }
        }
        for joint in 0..joints {
            let [a, b, c, d] = [0, 1, 2, 3].map(|corner| base + joint * 2 + corner);
            result.indices.extend([a, b, c]);
            if joint + 1 < joints {
                result.indices.extend([b, d, c]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patch() -> Mesh {
        let mut mesh = Mesh::default();
        mesh.quad(
            [[0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [1.0, 0.0, 0.0]],
            [[0.0; 2]; 4],
            [0.0, 1.0, 0.0],
        );
        mesh
    }

    #[test]
    fn strands_follow_the_density_and_the_cover() {
        let fur = Fur {
            density: 1000.0,
            ..Fur::default()
        };
        let corners = 2 * fur.joints as usize + 1;
        let full = fur.grow(&patch(), |_| 1.0).vertices.len() / corners;
        assert!((998..=1000).contains(&full), "{full}");
        let half = fur.grow(&patch(), |p| f32::from(p.x < 0.5));
        assert!(half.vertices.len() / corners < 600);
        assert!(half.vertices.iter().all(|vertex| vertex.position[0] < 0.6));
        assert!(fur.grow(&patch(), |_| 0.0).indices.is_empty());
    }

    #[test]
    fn strands_leave_the_skin_and_stay_within_their_length() {
        let fur = Fur {
            density: 500.0,
            curl: 0.005,
            turns: 2.0,
            joints: 6,
            ..Fur::default()
        };
        let grown = fur.grow(&patch(), |_| 1.0);
        let highest = grown
            .vertices
            .iter()
            .map(|vertex| vertex.position[1])
            .fold(0.0, f32::max);
        assert!(highest > 0.02 && highest < 0.08, "{highest}");
        assert_eq!(grown.triangle_count() * 13, grown.vertices.len() * 11);
        assert!(
            grown
                .indices
                .iter()
                .all(|index| (*index as usize) < grown.vertices.len())
        );
    }
}
