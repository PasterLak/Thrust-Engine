use crate::actors::Rest;
use crate::device::{Attribute, Buffer, BufferKind, Device, Format};
use crate::materials::Materials;
use crate::programs::Look;
use crate::ranges::Ranges;
use thrust_asset::{Influence, Mesh, Vertex, bounding_sphere};
use thrust_core::math::Vec3;
use thrust_core::{Error, Result, bytemuck};
use thrust_scene::{SceneDesc, SceneMesh};

const VERTEX: usize = size_of::<Vertex>();
const INFLUENCE: usize = size_of::<Influence>();
const INDEX: usize = 2;

pub(crate) struct Part {
    pub mesh: u32,
    pub material: u32,
    pub look: Look,
    pub first_vertex: u32,
    pub vertices: u32,
    pub first_index: u32,
    pub units: u32,
    pub indices: u32,
    pub wide: bool,
    pub influences: u32,
    pub morphs: [i32; 4],
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Shape {
    pub center: Vec3,
    pub radius: f32,
    pub alive: bool,
    pub users: u32,
}

struct Flexible {
    mesh: usize,
    part: usize,
    first_vertex: u32,
    vertices: Vec<Vertex>,
    changed: bool,
}

pub(crate) struct Meshes {
    pub shapes: Vec<Shape>,
    pub parts: Vec<Part>,
    part_limit: usize,
    vertices: Buffer,
    indices: Buffer,
    influences: Buffer,
    free_vertices: Ranges,
    free_indices: Ranges,
    flexible: Vec<Flexible>,
}

fn units(mesh: &Mesh) -> (bool, usize) {
    let wide = mesh.vertices.len() > usize::from(u16::MAX);
    let units = mesh.indices.len() * if wide { 2 } else { 1 };
    (wide, units.next_multiple_of(2))
}

fn sound(mesh: &Mesh) -> Result<()> {
    let most = mesh.indices.iter().copied().max().unwrap_or(0) as usize;
    if most >= mesh.vertices.len().max(1) || !mesh.indices.len().is_multiple_of(3) {
        return Err(Error::new("gl.scene", "indices of a mesh are out of range"));
    }
    Ok(())
}

impl Meshes {
    pub fn new(device: &Device, desc: &SceneDesc, materials: &Materials, rest: &Rest) -> Result<Self> {
        let parts = || desc.meshes.iter().flat_map(|mesh| &mesh.parts);
        let reserve = (desc.room.megabytes as usize) << 20;
        let vertex_count =
            parts().map(|(_, mesh)| mesh.vertices.len()).sum::<usize>() + reserve * 2 / 3 / VERTEX;
        let index_units = parts().map(|(_, mesh)| units(mesh).1).sum::<usize>() + reserve / 3 / INDEX;
        let influences = bytemuck::cast_slice::<_, u8>(&rest.influences);
        let part_limit = parts().count() + desc.room.parts;
        let mut output = Self {
            shapes: Vec::with_capacity(desc.meshes.len() + desc.room.meshes),
            parts: Vec::with_capacity(part_limit),
            part_limit,
            vertices: device.buffer(BufferKind::Vertices, vertex_count * VERTEX, reserve > 0)?,
            indices: device.buffer(BufferKind::Indices, index_units * INDEX, reserve > 0)?,
            influences: device.buffer(BufferKind::Vertices, influences.len(), false)?,
            free_vertices: Ranges::new(vertex_count as u32),
            free_indices: Ranges::new(index_units as u32),
            flexible: Vec::new(),
        };
        device.write_buffer(&output.influences, 0, influences)?;
        for (index, mesh) in desc.meshes.iter().enumerate() {
            output.shapes.push(Shape::default());
            output.place(device, index, mesh, materials, Some(rest))?;
            if mesh.flexible {
                output.keep(index, mesh);
            }
        }
        output.sort();
        output
            .shapes
            .resize(desc.meshes.len() + desc.room.meshes, Shape::default());
        Ok(output)
    }

    fn keep(&mut self, index: usize, mesh: &SceneMesh) {
        let first = self.parts.len() - mesh.parts.len();
        for (part, (_, source)) in mesh.parts.iter().enumerate() {
            self.flexible.push(Flexible {
                mesh: index,
                part,
                first_vertex: self.parts[first + part].first_vertex,
                vertices: source.vertices.clone(),
                changed: false,
            });
        }
    }

    pub fn pose(&mut self, mesh: usize, part: usize) -> Option<&mut [Vertex]> {
        let found = self
            .flexible
            .iter_mut()
            .find(|entry| (entry.mesh, entry.part) == (mesh, part))?;
        found.changed = true;
        Some(&mut found.vertices)
    }

    pub fn flush(&mut self, device: &Device) -> Result<()> {
        for entry in &mut self.flexible {
            if std::mem::take(&mut entry.changed) {
                let bytes = bytemuck::cast_slice(&entry.vertices);
                device.write_buffer(&self.vertices, entry.first_vertex as usize * VERTEX, bytes)?;
            }
        }
        Ok(())
    }

    pub fn place(
        &mut self,
        device: &Device,
        index: usize,
        mesh: &SceneMesh,
        materials: &Materials,
        rest: Option<&Rest>,
    ) -> Result<()> {
        if self.parts.len() + mesh.parts.len() > self.part_limit {
            return Err(Error::new("render.room", "no room for more mesh parts"));
        }
        for (material, part) in &mesh.parts {
            sound(part)?;
            if !materials.exists(*material) {
                return Err(Error::new("gl.scene", "a mesh uses a missing material"));
            }
        }
        let first = self.parts.len();
        for (number, (material, part)) in mesh.parts.iter().enumerate() {
            let (wide, units) = units(part);
            let count = part.vertices.len() as u32;
            let place = self.free_vertices.take(count);
            let start = self.free_indices.take(units as u32);
            let (Some(first_vertex), Some(first_index)) = (place, start) else {
                if let Some(start) = place {
                    self.free_vertices.give(start, count);
                }
                if let Some(start) = start {
                    self.free_indices.give(start, units as u32);
                }
                self.release(first);
                return Err(Error::new("gl.memory", "no room for the vertices of a mesh"));
            };
            let skin = rest.and_then(|rest| rest.part(index, number));
            let look = materials.look(*material, skin.is_some());
            self.parts.push(Part {
                mesh: index as u32,
                material: *material as u32,
                look: look.unwrap_or(Look {
                    water: false,
                    skinned: skin.is_some(),
                    cutout: false,
                    bumpy: false,
                }),
                first_vertex,
                vertices: count,
                first_index,
                units: units as u32,
                indices: if look.is_some() {
                    part.indices.len() as u32
                } else {
                    0
                },
                wide,
                influences: skin.map_or(0, |skin| skin.influences),
                morphs: skin.map_or([0; 4], |skin| skin.morphs),
            });
            let bytes = bytemuck::cast_slice(&part.vertices);
            device.write_buffer(&self.vertices, first_vertex as usize * VERTEX, bytes)?;
            let offset = first_index as usize * INDEX;
            if wide {
                device.write_buffer(&self.indices, offset, bytemuck::cast_slice(&part.indices))?;
            } else {
                let narrow: Vec<u16> = part.indices.iter().map(|index| *index as u16).collect();
                device.write_buffer(&self.indices, offset, bytemuck::cast_slice(&narrow))?;
            }
        }
        let vertices = mesh.parts.iter().flat_map(|(_, part)| &part.vertices);
        let (center, radius) = bounding_sphere(vertices);
        self.shapes[index] = Shape {
            center,
            radius: radius * if mesh.flexible { 1.5 } else { 1.0 },
            alive: true,
            users: 0,
        };
        Ok(())
    }

    fn release(&mut self, first: usize) {
        for part in self.parts.drain(first..) {
            self.free_vertices.give(part.first_vertex, part.vertices);
            self.free_indices.give(part.first_index, part.units);
        }
    }

    pub fn remove(&mut self, index: usize) {
        self.parts.sort_unstable_by_key(|part| part.mesh == index as u32);
        let first = self.parts.partition_point(|part| part.mesh != index as u32);
        self.release(first);
        self.shapes[index] = Shape::default();
        self.sort();
    }

    pub fn sort(&mut self) {
        self.parts
            .sort_unstable_by_key(|part| (part.look, part.material, part.mesh, part.first_index));
    }

    pub fn bind_indices(&self, device: &Device) {
        device.bind_indices(&self.indices);
    }

    pub fn bind_part(&self, device: &Device, part: &Part, shadow: bool) {
        let start = part.first_vertex as usize * VERTEX;
        let vertex = |slot, count, format, offset| Attribute {
            slot,
            count,
            format,
            stride: VERTEX as i32,
            offset: start + offset,
            per_instance: false,
        };
        device.attribute(&self.vertices, &vertex(0, 3, Format::Float, 0));
        if !shadow {
            device.attribute(&self.vertices, &vertex(1, 2, Format::SignedUnit16, 12));
        }
        device.attribute(&self.vertices, &vertex(2, 2, Format::Float, 16));
        if part.look.skinned {
            let start = part.influences as usize * INFLUENCE;
            let influence = |slot, format, offset| Attribute {
                slot,
                count: 4,
                format,
                stride: INFLUENCE as i32,
                offset: start + offset,
                per_instance: false,
            };
            device.attribute(&self.influences, &influence(4, Format::Integer16, 0));
            device.attribute(&self.influences, &influence(5, Format::Unit16, 8));
        }
    }

    pub fn draw(&self, device: &Device, part: &Part, instances: u32) {
        device.draw_indexed(
            part.indices,
            part.first_index as usize * INDEX,
            part.wide,
            instances,
        );
    }

    pub fn buffer_bytes(&self) -> usize {
        self.vertices.size() + self.indices.size() + self.influences.size()
    }

    pub fn delete(self, device: &Device) {
        for buffer in [self.vertices, self.indices, self.influences] {
            device.delete_buffer(buffer);
        }
    }
}
