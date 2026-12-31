use bytemuck::{Pod, Zeroable};
use thrust_core::math::{Vec3, vec3};
use thrust_core::{Error, Result};

#[derive(Clone, Copy, Default, Pod, Zeroable, Debug, PartialEq)]
#[repr(C)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: u32,
    pub uv: [f32; 2],
}

#[derive(Clone, Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl Mesh {
    pub fn cuboid(half: Vec3) -> Self {
        let mut mesh = Self::default();
        for axis in 0..3 {
            for side in [-1.0, 1.0] {
                let mut normal = Vec3::ZERO;
                normal[axis] = side;
                let across = vec3(normal.y, normal.z, normal.x);
                let along = normal.cross(across);
                let spots = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
                let corners = spots.map(|[u, v]: [f32; 2]| {
                    let turned = normal + across * (u * 2.0 - 1.0) + along * (v * 2.0 - 1.0);
                    (turned * half).to_array()
                });
                mesh.quad(corners, spots, normal.to_array());
            }
        }
        mesh
    }

    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    pub fn check(&self) -> Result<()> {
        let (vertices, indices) = (self.vertices.len(), self.indices.len());
        if !indices.is_multiple_of(3) {
            let text = format!("{indices} indices do not make whole triangles");
            return Err(Error::new("asset.mesh", text));
        }
        match self.indices.iter().find(|index| **index as usize >= vertices) {
            Some(index) => {
                let text = format!("index {index} is beyond the {vertices} vertices");
                Err(Error::new("asset.mesh", text))
            }
            None => Ok(()),
        }
    }

    pub fn append(&mut self, other: &Mesh) {
        let base = self.vertices.len() as u32;
        self.vertices.extend_from_slice(&other.vertices);
        self.indices
            .extend(other.indices.iter().map(|index| index + base));
    }

    pub fn quad(&mut self, corners: [[f32; 3]; 4], uvs: [[f32; 2]; 4], normal: [f32; 3]) {
        let base = self.vertices.len() as u32;
        let normal = encode_normal(normal);
        self.vertices
            .extend(
                corners
                    .into_iter()
                    .zip(uvs)
                    .map(|(position, uv)| Vertex { position, normal, uv }),
            );
        self.indices.extend([0, 1, 2, 0, 2, 3].map(|index| index + base));
    }
}

pub fn encode_normal(normal: [f32; 3]) -> u32 {
    let sum = normal.iter().map(|value| value.abs()).sum::<f32>().max(1e-20);
    let [mut x, mut y, z] = normal.map(|value| value / sum);
    if z < 0.0 {
        let folded = [
            (1.0 - y.abs()) * 1f32.copysign(x),
            (1.0 - x.abs()) * 1f32.copysign(y),
        ];
        [x, y] = folded;
    }
    let pack = |value: f32| u32::from((value.clamp(-1.0, 1.0) * 32767.0).round() as i16 as u16);
    pack(x) | (pack(y) << 16)
}

pub fn decode_normal(packed: u32) -> [f32; 3] {
    let x = f32::from(packed as u16 as i16) / 32767.0;
    let y = f32::from((packed >> 16) as u16 as i16) / 32767.0;
    let z = 1.0 - x.abs() - y.abs();
    let fold = (-z).max(0.0);
    let normal = [x - fold.copysign(x), y - fold.copysign(y), z];
    let length = normal.iter().map(|v| v * v).sum::<f32>().sqrt();
    normal.map(|value| value / length)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normals_survive_encoding() {
        for normal in [
            [1.0, 0.0, 0.0],
            [0.0, -1.0, 0.0],
            [0.0, 0.0, -1.0],
            [0.48, 0.6, -0.64],
            [-0.48, 0.6, 0.64],
        ] {
            let decoded = decode_normal(encode_normal(normal));
            for axis in 0..3 {
                assert!(
                    (decoded[axis] - normal[axis]).abs() < 1e-3,
                    "{normal:?} became {decoded:?}"
                );
            }
        }
    }
}
