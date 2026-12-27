use crate::mesh::{Mesh, Vertex, encode_normal};
use std::f32::consts::TAU;
use thrust_core::math::Vec3;

const MOST_SIDES: u32 = 8;

#[derive(Clone, Copy, Debug)]
pub struct Strands {
    pub thickness: f32,
    pub taper: f32,
    pub sides: u32,
}

impl Default for Strands {
    fn default() -> Self {
        Self {
            thickness: 0.0001,
            taper: 0.6,
            sides: 1,
        }
    }
}

impl Strands {
    pub fn add(&self, mesh: &mut Mesh, points: &[Vec3], outward: Vec3, tone: f32, turn: f32) {
        let joints = points.len();
        if joints < 2 {
            return;
        }
        let corners = if self.sides < 3 {
            2
        } else {
            self.sides.min(MOST_SIDES)
        };
        let tube = corners > 2;
        let base = mesh.vertices.len() as u32;
        for (joint, point) in points.iter().enumerate() {
            let along = joint as f32 / (joints - 1) as f32;
            let ahead = points[(joint + 1).min(joints - 1)] - points[joint.saturating_sub(1)];
            let ahead = ahead.normalize_or(outward);
            let normal = (outward - ahead * outward.dot(ahead)).normalize_or(ahead.any_orthonormal_vector());
            let side = ahead.cross(normal);
            let radius = self.thickness * 0.5 * (1.0 - self.taper * along * along);
            for corner in 0..corners {
                let angle = turn + corner as f32 / corners as f32 * TAU;
                let away = side * angle.cos() + normal * angle.sin();
                let shown = if tube {
                    (away + normal * 0.6).normalize_or(normal)
                } else {
                    normal
                };
                mesh.vertices.push(Vertex {
                    position: (*point + away * radius).to_array(),
                    normal: encode_normal(shown.to_array()),
                    uv: [along, tone],
                });
            }
        }
        let faces = if tube { corners } else { 1 };
        for joint in 0..joints as u32 - 1 {
            for face in 0..faces {
                let next = (face + 1) % corners;
                let row = base + joint * corners;
                let [a, b] = [row + face, row + next];
                let [c, d] = [a + corners, b + corners];
                mesh.indices.extend([a, b, c, b, d, c]);
            }
        }
    }

    pub fn corners(&self, joints: usize) -> usize {
        let sides = if self.sides < 3 {
            2
        } else {
            self.sides.min(MOST_SIDES)
        };
        if joints < 2 { 0 } else { joints * sides as usize }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_core::math::vec3;

    fn line() -> Vec<Vec3> {
        (0..5).map(|joint| vec3(0.0, joint as f32 * 0.1, 0.0)).collect()
    }

    #[test]
    fn ribbons_and_tubes_keep_their_width() {
        for sides in [1, 4] {
            let strands = Strands {
                thickness: 0.02,
                taper: 0.0,
                sides,
            };
            let mut mesh = Mesh::default();
            strands.add(&mut mesh, &line(), Vec3::Z, 0.5, 0.3);
            assert_eq!(mesh.vertices.len(), strands.corners(5));
            for vertex in &mesh.vertices {
                let [x, _, z] = vertex.position;
                assert!((x.hypot(z) - 0.01).abs() < 1e-6);
            }
            assert!(
                mesh.indices
                    .iter()
                    .all(|index| (*index as usize) < mesh.vertices.len())
            );
        }
    }

    #[test]
    fn single_points_and_folded_strands_stay_finite() {
        let mut mesh = Mesh::default();
        Strands::default().add(&mut mesh, &[Vec3::ZERO], Vec3::Y, 0.0, 0.0);
        assert!(mesh.vertices.is_empty());
        Strands::default().add(&mut mesh, &[Vec3::ZERO; 3], Vec3::Y, 0.0, 0.0);
        assert!(
            mesh.vertices
                .iter()
                .all(|vertex| vertex.position.iter().all(|part| part.is_finite()))
        );
    }
}
