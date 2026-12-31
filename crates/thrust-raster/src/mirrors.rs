use crate::backend::Backend;
use crate::cascades::{Eye, Volume};
use crate::floors::{Bounds, seen};
use crate::world::World;
use thrust_asset::{Mesh, decode_normal};
use thrust_core::QuickMap;
use thrust_core::math::{Vec3, Vec3A, Vec4};
use thrust_scene::{Material, SceneMesh};

const MOST_FACES: usize = 16;
const SMOOTH: f32 = 0.1;
const METAL: f32 = 0.5;
const LEAST_AREA: f32 = 0.15;
const LEAST_SHARE: f32 = 0.15;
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
    wanted: bool,
    smooth: Vec<bool>,
    shapes: QuickMap<usize, Vec<(usize, Face)>>,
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
    pub fn new(wanted: bool) -> Self {
        Self {
            wanted,
            ..Self::default()
        }
    }

    pub fn polish(&mut self, material: usize, look: &Material) -> bool {
        let smooth = self.wanted && is_mirror(look);
        if self.smooth.len() <= material {
            if !smooth {
                return false;
            }
            self.smooth.resize(material + 1, false);
        }
        std::mem::replace(&mut self.smooth[material], smooth) != smooth
    }

    pub fn learn(&mut self, mesh: usize, parts: &SceneMesh) {
        self.shapes.remove(&mesh);
        if !self.wanted || parts.flexible {
            return;
        }
        let faces = parts.parts.iter().flat_map(|(material, part)| {
            let faces = flat_faces(part).into_iter();
            faces.map(|face| (material.0, face))
        });
        let faces: Vec<_> = faces.collect();
        if !faces.is_empty() {
            self.shapes.insert(mesh, faces);
        }
    }

    pub fn put(&mut self, instance: usize, mesh: usize) {
        let smooth = |material: usize| self.smooth.get(material).copied().unwrap_or(false);
        let faces = self.shapes.get(&mesh).into_iter().flatten();
        let faces = faces.filter(|(material, _)| smooth(*material));
        self.faces.extend(faces.map(|(_, face)| (instance, *face)));
    }

    pub fn take(&mut self, instance: usize) {
        self.faces.retain(|(index, _)| *index != instance);
    }

    pub fn forget(&mut self, mesh: usize) {
        self.shapes.remove(&mesh);
    }

    pub fn clear(&mut self) {
        self.faces.clear();
    }

    pub fn choose<B: Backend>(&self, world: &World<B>, eye: &Eye, volume: &Volume) -> Option<Mirror> {
        let mut best = (0.0, None);
        for (index, face) in &self.faces {
            if !world.is_shown(*index) {
                continue;
            }
            let matrix = world.matrix(*index);
            let center = matrix.transform_point3(face.center);
            let turned = matrix.matrix3.inverse().transpose() * Vec3A::from(face.normal);
            let normal = Vec3::from(turned).normalize_or(Vec3::Y);
            let distance = (eye.place - center).dot(normal);
            let area = face.area * matrix.matrix3.determinant().abs() * turned.length();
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
    use thrust_scene::MaterialId;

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

    #[test]
    fn every_side_of_a_box_may_be_a_mirror() {
        let mut mesh = Mesh::default();
        for (normal, along) in [(Vec3::X, Vec3::Y), (Vec3::Y, Vec3::Z), (Vec3::Z, Vec3::X)] {
            for normal in [normal, -normal] {
                let across = normal.cross(along);
                let corner = |a: f32, b: f32| (normal + along * a + across * b).to_array();
                mesh.quad(
                    [
                        corner(-1.0, -1.0),
                        corner(1.0, -1.0),
                        corner(1.0, 1.0),
                        corner(-1.0, 1.0),
                    ],
                    [[0.0; 2]; 4],
                    normal.to_array(),
                );
            }
        }
        assert_eq!(flat_faces(&mesh).len(), 6);
    }

    #[test]
    fn a_mirror_follows_its_material_and_its_instance() {
        let mut mesh = Mesh::default();
        mesh.quad(
            [
                [-1.0, 0.0, 1.0],
                [1.0, 0.0, 1.0],
                [1.0, 0.0, -1.0],
                [-1.0, 0.0, -1.0],
            ],
            [[0.0; 2]; 4],
            [0.0, 1.0, 0.0],
        );
        let sheet = SceneMesh {
            parts: vec![(MaterialId(3), mesh)],
            flexible: false,
        };
        let smooth = Material {
            metal: 1.0,
            roughness: 0.02,
            ..Material::default()
        };
        let mut mirrors = Mirrors::new(true);
        mirrors.learn(5, &sheet);
        mirrors.put(7, 5);
        assert!(mirrors.faces.is_empty());
        assert!(mirrors.polish(3, &smooth));
        assert!(!mirrors.polish(3, &smooth));
        mirrors.put(7, 5);
        assert_eq!(mirrors.faces.len(), 1);
        mirrors.take(7);
        assert!(mirrors.faces.is_empty());
        let mut off = Mirrors::new(false);
        off.learn(5, &sheet);
        assert!(!off.polish(3, &smooth) && off.shapes.is_empty());
    }
}
