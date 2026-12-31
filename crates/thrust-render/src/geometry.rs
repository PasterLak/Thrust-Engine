use crate::clusters::{ClusterList, MeshClusters};
use crate::loading::{DeformRecord, GeometryRecord, Pose, STALE_FRAMES};
use crate::scene::{Material, SceneMesh};
use thrust_asset::{Mesh, Vertex};
use thrust_core::{Error, Result, bytemuck};
use thrust_gpu::{BlasGeometry, BlasId, BufferKind, Gpu, Uploader};

#[derive(Default)]
pub(crate) struct Geometry {
    pub poses: Vec<Pose>,
    pub records: Vec<GeometryRecord>,
    pub deforms: Vec<DeformRecord>,
    pub flexible: Vec<(usize, BlasId)>,
    pub parts: Vec<Vec<BlasGeometry>>,
    pub twins: Vec<Option<usize>>,
    pub clusters: ClusterList,
}

pub(crate) fn no_shape() -> Error {
    Error::new("render.blas", "a mesh has no acceleration structure")
}

impl Geometry {
    pub fn borrow(&mut self, source: usize, mesh: &SceneMesh) {
        for (order, (material, _)) in mesh.parts.iter().enumerate() {
            let record = GeometryRecord {
                material: material.0 as u32,
                ..self.records[source + order]
            };
            self.records.push(record);
        }
        self.parts.push(Vec::new());
    }

    pub fn upload(
        &mut self,
        gpu: &mut Gpu,
        uploader: &mut Uploader,
        index: usize,
        mesh: &SceneMesh,
        materials: &[Material],
        clusters: &MeshClusters,
    ) -> Result<()> {
        if mesh.parts.is_empty() {
            return Err(Error::new("render.empty_mesh", "a mesh needs at least one part"));
        }
        let positions = |part: &Mesh| -> Vec<[f32; 3]> {
            let vertices = if mesh.flexible { &part.vertices[..] } else { &[] };
            vertices.iter().map(|vertex| vertex.position).collect()
        };
        let earlier: Vec<_> = mesh.parts.iter().map(|(_, part)| positions(part)).collect();
        let mut slices: Vec<&[u8]> = Vec::with_capacity(mesh.parts.len() * 3);
        for (order, ((_, part), earlier)) in mesh.parts.iter().zip(&earlier).enumerate() {
            let indices = clusters.get(order).map_or(&part.indices, |built| &built.indices);
            slices.push(bytemuck::cast_slice(&part.vertices));
            slices.push(bytemuck::cast_slice(indices));
            slices.push(bytemuck::cast_slice(earlier));
        }
        let buffer = uploader.buffer(gpu, &slices)?;
        let base = gpu.address(buffer)?;
        let mut vertices = 0;
        let mut geometry = Vec::with_capacity(mesh.parts.len());
        for (order, ((material, part), sizes)) in mesh.parts.iter().zip(slices.chunks(3)).enumerate() {
            let indices = vertices + sizes[0].len() as u64;
            let next = indices + sizes[1].len() as u64;
            let earlier = if mesh.flexible {
                (next - vertices) as u32
            } else {
                0
            };
            if mesh.flexible {
                self.add_pose(gpu, [index, order], part, base + vertices, earlier)?;
            }
            self.records.push(GeometryRecord {
                vertices: base + vertices,
                indices: base + indices,
                material: material.0 as u32,
                earlier,
                rest: 0,
            });
            let source = &materials[material.0];
            geometry.push(BlasGeometry {
                vertices: buffer,
                vertex_offset: vertices,
                vertex_stride: size_of::<Vertex>() as u64,
                vertex_count: part.vertices.len() as u32,
                indices: buffer,
                index_offset: indices,
                index_count: part.indices.len() as u32,
                opaque: source.opaque(),
            });
            vertices = next + sizes[2].len() as u64;
        }
        self.parts.push(geometry);
        Ok(())
    }

    fn add_pose(
        &mut self,
        gpu: &mut Gpu,
        [mesh, order]: [usize; 2],
        part: &Mesh,
        target: u64,
        earlier: u32,
    ) -> Result<()> {
        let size = size_of_val(part.vertices.as_slice()) as u64;
        let buffers = [
            gpu.create_buffer(size, BufferKind::Upload)?,
            gpu.create_buffer(size, BufferKind::Upload)?,
        ];
        self.deforms.push(DeformRecord {
            sources: [gpu.address(buffers[0])?, gpu.address(buffers[1])?],
            target,
            count: part.vertices.len() as u32,
            earlier,
        });
        self.poses.push(Pose {
            mesh,
            part: order,
            buffers,
            vertices: part.vertices.clone(),
            stale: STALE_FRAMES,
            reshaped: false,
        });
        Ok(())
    }

    pub fn build(
        &mut self,
        gpu: &mut Gpu,
        meshes: &[SceneMesh],
        skinned: impl Fn(usize) -> bool,
    ) -> Result<Vec<Option<BlasId>>> {
        let mut parts = std::mem::take(&mut self.parts);
        let mut dynamic = Vec::new();
        for (index, (part, mesh)) in parts.iter_mut().zip(meshes).enumerate() {
            if skinned(index) {
                part.clear();
            }
            if mesh.flexible {
                dynamic.push(gpu.create_dynamic_blas(&std::mem::take(part))?);
            }
        }
        parts.retain(|part| !part.is_empty());
        let places = meshes.iter().enumerate().filter(|(_, mesh)| mesh.flexible);
        self.flexible = places
            .map(|(index, _)| index)
            .zip(dynamic.iter().copied())
            .collect();
        let mut fixed = gpu.create_blas_batch(&parts)?.into_iter();
        let mut dynamic = dynamic.into_iter();
        let mut shapes: Vec<Option<BlasId>> = Vec::with_capacity(meshes.len());
        for (index, mesh) in meshes.iter().enumerate() {
            let shape = match self.twins[index] {
                _ if skinned(index) => None,
                Some(twin) => shapes[twin],
                None if mesh.flexible => Some(dynamic.next().ok_or_else(no_shape)?),
                None => Some(fixed.next().ok_or_else(no_shape)?),
            };
            shapes.push(shape);
        }
        Ok(shapes)
    }
}
