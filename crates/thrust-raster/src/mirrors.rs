use crate::backend::Backend;
use crate::cascades::{Eye, Volume};
use crate::floors::{Bounds, seen};
use crate::world::World;
use thrust_asset::{Mesh, decode_normal};
use thrust_core::math::{Vec3, Vec3A, Vec4};
use thrust_scene::{Material, SceneDesc};

const MOST_FACES: usize = 16;
const SMOOTH: f32 = 0.1;
const METAL: f32 = 0.5;
const LEAST_AREA: f32 = 0.15;
const LEAST_SHARE: f32 = 0.2;
const LEAST_DISTANCE: f32 = 0.02;

#[derive(Clone, Copy, Debug)]
struct Face {
    normal: Vec3,
    center: Vec3,
    bounds: Bounds,
    area: f32,
}

pub(crate) struct Mirror {
    pub plane: Vec4,
    pub bounds: Bounds,
}

#[derive(Default)]
pub(crate) struct Mirrors {
    faces: Vec<(usize, Face)>,
}

fn is_mirror(material: &Material) -> bool {
    material.roughness <= SMOOTH
        && material.metal >= METAL
        && material.normal.is_none()
        && material.arm.is_none()
}

fn flat_faces(mesh: &Mesh) -> Vec<Face> {
    let mut groups: Vec<Face> = Vec::new();
    let corner = |index: u32| Vec3::from(mesh.vertices[index as usize].position);
    let (triangles, _) = mesh.indices.as_chunks::<3>();
    for triangle in triangles {
        let [a, b, c] = triangle.map(corner);
        let outward = Vec3::from(decode_normal(mesh.vertices[triangle[0] as usize].normal));
        let double = (b - a).cross(c - a);
        let area = double.length() * 0.5;
        if area < 1e-8 {
            continue;
        }
        let mut normal = double.normalize();
        if normal.dot(outward) < 0.0 {
            normal = -normal;
        }
        let middle = (a + b + c) / 3.0;
        let same =
            |face: &Face| face.normal.dot(normal) > 0.9999 && (middle - face.center).dot(normal).abs() < 1e-3;
        let place = groups.iter().position(same).unwrap_or(groups.len());
        if let Some(face) = groups.get_mut(place) {
            face.center = (face.center * face.area + middle * area) / (face.area + area);
            face.area += area;
        } else if groups.len() == MOST_FACES {
            return Vec::new();
        } else {
            groups.push(Face {
                normal,
                center: middle,
                bounds: Bounds::EMPTY,
                area,
            });
        }
        for corner in [a, b, c] {
            groups[place].bounds.hold(corner);
        }
    }
    let whole = groups.iter().map(|face| face.area).sum::<f32>();
    groups.retain(|face| face.area > whole * LEAST_SHARE);
    groups
}

impl Mirrors {
    pub fn new(desc: &SceneDesc) -> Self {
        let mut faces = Vec::new();
        for (index, instance) in desc.instances.iter().enumerate() {
            let Some(mesh) = desc.meshes.get(instance.mesh).filter(|mesh| !mesh.flexible) else {
                continue;
            };
            for (material, part) in &mesh.parts {
                if desc.materials.get(*material).is_some_and(is_mirror) {
                    faces.extend(flat_faces(part).into_iter().map(|face| (index, face)));
                }
            }
        }
        Self { faces }
    }

    pub fn choose<B: Backend>(&self, world: &World<B>, eye: &Eye, volume: &Volume) -> Option<Mirror> {
        let mut best = (0.0, None);
        for (index, face) in &self.faces {
            if !world.is_shown(*index) {
                continue;
            }
            let matrix = world.matrix(*index);
            let scale = matrix.matrix3.determinant().abs().cbrt();
            let center = matrix.transform_point3(face.center);
            let turned = matrix.matrix3.inverse().transpose() * Vec3A::from(face.normal);
            let normal = Vec3::from(turned).normalize_or(Vec3::Y);
            let distance = (eye.place - center).dot(normal);
            let area = face.area * scale * scale;
            let bounds = face.bounds.moved(&matrix);
            if area < LEAST_AREA || distance < LEAST_DISTANCE || !seen(volume, &bounds) {
                continue;
            }
            let score = area * distance / eye.place.distance(center).powi(3);
            if score > best.0 {
                best = (
                    score,
                    Some(Mirror {
                        plane: normal.extend(-normal.dot(center)),
                        bounds,
                    }),
                );
            }
        }
        best.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flat_sheet_is_a_mirror_and_its_edges_are_not() {
        let mut mesh = Mesh::default();
        let mut side = |z: f32, normal: f32| {
            mesh.quad(
                [[-1.0, -1.0, z], [1.0, -1.0, z], [1.0, 1.0, z], [-1.0, 1.0, z]],
                [[0.0; 2]; 4],
                [0.0, 0.0, normal],
            );
        };
        side(0.01, 1.0);
        side(-0.01, -1.0);
        mesh.quad(
            [
                [-1.0, 1.0, -0.01],
                [1.0, 1.0, -0.01],
                [1.0, 1.0, 0.01],
                [-1.0, 1.0, 0.01],
            ],
            [[0.0; 2]; 4],
            [0.0, 1.0, 0.0],
        );
        let faces = flat_faces(&mesh);
        assert_eq!(faces.len(), 2);
        assert!(faces.iter().all(|face| (face.area - 4.0).abs() < 1e-4));
        assert!(faces[0].normal.z > 0.99 && faces[1].normal.z < -0.99);
        let bounds = faces[0].bounds;
        assert!((bounds.high - bounds.low - Vec3::new(2.0, 2.0, 0.0)).length() < 1e-4);
    }
}
