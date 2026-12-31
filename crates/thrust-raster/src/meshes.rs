use crate::actors::Rest;
use crate::backend::{Backend, BufferKind, BufferUse};
use crate::floors::Bounds;
use crate::materials::{Look, Materials};
use thrust_asset::{Influence, Mesh, Vertex, bounding_sphere};
use thrust_core::math::Vec3;
use thrust_core::{Error, Ranges, Result, bytemuck};
use thrust_scene::{SceneDesc, SceneMesh};

pub const VERTEX: usize = size_of::<Vertex>();
pub const INFLUENCE: usize = size_of::<Influence>();
pub const INDEX: usize = 2;

pub struct Part {
    pub mesh: u32,
    pub material: u32,
    pub look: Look,
    pub thin: bool,
    pub first_vertex: u32,
    pub vertices: u32,
    pub first_index: u32,
    pub units: u32,
    pub indices: u32,
    pub wide: bool,
    pub influences: u32,
    pub morphs: [i32; 4],
}

pub struct Batch<'a> {
    pub part: &'a Part,
    pub start: u32,
    pub count: u32,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Shape {
    pub center: Vec3,
    pub radius: f32,
    pub bounds: Option<Bounds>,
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

pub(crate) struct Meshes<B: Backend> {
    pub shapes: Vec<Shape>,
    pub parts: Vec<Part>,
    of_mesh: Vec<(u32, u32)>,
    part_limit: usize,
    pub vertices: B::Buffer,
    pub indices: B::Buffer,
    pub influences: B::Buffer,
    free_vertices: Ranges,
    free_indices: Ranges,
    flexible: Vec<Flexible>,
}

fn units(mesh: &Mesh) -> (bool, usize) {
    let wide = mesh.vertices.len() > usize::from(u16::MAX);
    let units = mesh.indices.len() * if wide { 2 } else { 1 };
    (wide, units.next_multiple_of(2))
}

fn narrow(mesh: &Mesh, units: usize) -> Vec<u16> {
    let mut indices = Vec::with_capacity(units);
    indices.extend(mesh.indices.iter().map(|index| *index as u16));
    indices.resize(units, 0);
    indices
}

fn sound(mesh: &Mesh) -> Result<()> {
    let most = mesh.indices.iter().copied().max().unwrap_or(0) as usize;
    if most >= mesh.vertices.len().max(1) || !mesh.indices.len().is_multiple_of(3) {
        return Err(Error::new("raster.scene", "indices of a mesh are out of range"));
    }
    Ok(())
}

impl<B: Backend> Meshes<B> {
    pub fn new(device: &B, desc: &SceneDesc, materials: &Materials<B>, rest: &Rest) -> Result<Self> {
        let parts = || desc.meshes.iter().flat_map(|mesh| &mesh.parts);
        let reserve = (desc.room.megabytes as usize) << 20;
        let vertex_count =
            parts().map(|(_, mesh)| mesh.vertices.len()).sum::<usize>() + reserve * 2 / 3 / VERTEX;
        let index_units = parts().map(|(_, mesh)| units(mesh).1).sum::<usize>() + reserve / 3 / INDEX;
        let influences = bytemuck::cast_slice::<_, u8>(&rest.influences);
        let part_limit = parts().count() + desc.room.parts;
        let changes = reserve > 0 || desc.meshes.iter().any(|mesh| mesh.flexible);
        let usage = |changes| {
            if changes {
                BufferUse::Patched
            } else {
                BufferUse::Fixed
            }
        };
        let mut output = Self {
            shapes: Vec::with_capacity(desc.meshes.len() + desc.room.meshes),
            parts: Vec::with_capacity(part_limit),
            of_mesh: Vec::with_capacity(part_limit),
            part_limit,
            vertices: device.buffer(BufferKind::Vertices, vertex_count * VERTEX, usage(changes))?,
            indices: device.buffer(BufferKind::Indices, index_units * INDEX, usage(reserve > 0))?,
            influences: device.buffer(BufferKind::Vertices, influences.len(), BufferUse::Fixed)?,
            free_vertices: Ranges::new(vertex_count as u64),
            free_indices: Ranges::new(index_units as u64),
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

    pub fn flush(&mut self, device: &B, mut changed: impl FnMut(usize)) -> Result<()> {
        for entry in &mut self.flexible {
            if std::mem::take(&mut entry.changed) {
                changed(entry.mesh);
                let bytes = bytemuck::cast_slice(&entry.vertices);
                device.write_buffer(&self.vertices, entry.first_vertex as usize * VERTEX, bytes)?;
            }
        }
        Ok(())
    }

    pub fn place(
        &mut self,
        device: &B,
        index: usize,
        mesh: &SceneMesh,
        materials: &Materials<B>,
        rest: Option<&Rest>,
    ) -> Result<()> {
        if self.parts.len() + mesh.parts.len() > self.part_limit {
            return Err(Error::new("render.room", "no room for more mesh parts"));
        }
        for (material, part) in &mesh.parts {
            sound(part)?;
            if !materials.exists(material.0) {
                return Err(Error::new("raster.scene", "a mesh uses a missing material"));
            }
        }
        let first = self.parts.len();
        for (number, (material, part)) in mesh.parts.iter().enumerate() {
            let (wide, units) = units(part);
            let count = part.vertices.len() as u32;
            let place = self.free_vertices.take(u64::from(count), 1);
            let start = self.free_indices.take(units as u64, 1);
            let (Some(first_vertex), Some(first_index)) = (place, start) else {
                if let Some(start) = place {
                    self.free_vertices.give(start, u64::from(count));
                }
                if let Some(start) = start {
                    self.free_indices.give(start, units as u64);
                }
                self.release(first);
                return Err(Error::new("raster.memory", "no room for the vertices of a mesh"));
            };
            let skin = rest.and_then(|rest| rest.part(index, number));
            let look = materials.look(material.0, skin.is_some());
            self.parts.push(Part {
                mesh: index as u32,
                material: material.0 as u32,
                look: look.unwrap_or(Look {
                    water: false,
                    veil: false,
                    glass: false,
                    skinned: skin.is_some(),
                    cutout: false,
                    bumpy: false,
                    layered: false,
                    shader: 0,
                }),
                thin: materials.is_thin(material.0),
                first_vertex: first_vertex as u32,
                vertices: count,
                first_index: first_index as u32,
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
                device.write_buffer(&self.indices, offset, bytemuck::cast_slice(&narrow(part, units)))?;
            }
        }
        let vertices = mesh.parts.iter().flat_map(|(_, part)| &part.vertices);
        let (center, radius) = bounding_sphere(vertices.clone());
        let mut bounds = Bounds::EMPTY;
        vertices.for_each(|vertex| bounds.hold(vertex.position.into()));
        self.shapes[index] = Shape {
            center,
            radius: radius * if mesh.flexible { 1.5 } else { 1.0 },
            bounds: Some(bounds),
            alive: true,
            users: 0,
        };
        Ok(())
    }

    fn release(&mut self, first: usize) {
        for part in self.parts.drain(first..) {
            self.free_vertices
                .give(u64::from(part.first_vertex), u64::from(part.vertices));
            self.free_indices
                .give(u64::from(part.first_index), u64::from(part.units));
        }
    }

    pub fn remove(&mut self, index: usize) {
        self.parts.sort_unstable_by_key(|part| part.mesh == index as u32);
        let first = self.parts.partition_point(|part| part.mesh != index as u32);
        self.release(first);
        self.shapes[index] = Shape::default();
        self.sort();
    }

    pub fn look_again(&mut self, materials: &Materials<B>) {
        let mut moved = false;
        for part in &mut self.parts {
            part.thin = materials.is_thin(part.material as usize);
            let look = materials.look(part.material as usize, part.look.skinned);
            if let Some(look) = look.filter(|look| *look != part.look) {
                part.look = look;
                moved = true;
            }
        }
        if moved {
            self.sort();
        }
    }

    pub fn sort(&mut self) {
        self.parts
            .sort_unstable_by_key(|part| (part.look, part.material, part.mesh, part.first_index));
        self.of_mesh.clear();
        let parts = self.parts.iter().zip(0..);
        self.of_mesh.extend(parts.map(|(part, index)| (part.mesh, index)));
        self.of_mesh.sort_unstable();
    }

    pub fn parts_of(&self, mesh: u32) -> impl Iterator<Item = &Part> {
        let first = self.of_mesh.partition_point(|(other, _)| *other < mesh);
        let own = self.of_mesh[first..]
            .iter()
            .take_while(move |(other, _)| *other == mesh);
        own.map(|(_, part)| &self.parts[*part as usize])
    }

    pub fn buffer_bytes(&self) -> usize {
        B::buffer_bytes(&self.vertices) + B::buffer_bytes(&self.indices) + B::buffer_bytes(&self.influences)
    }

    pub fn delete(self, device: &B) {
        for buffer in [self.vertices, self.indices, self.influences] {
            device.delete_buffer(buffer);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_indices_fill_whole_words() {
        for triangles in 1..4 {
            let mesh = Mesh {
                vertices: vec![bytemuck::Zeroable::zeroed(); 3],
                indices: [0, 1, 2].repeat(triangles),
            };
            let (wide, units) = units(&mesh);
            let bytes = narrow(&mesh, units).len() * INDEX;
            assert!(!wide && bytes.is_multiple_of(4) && bytes >= triangles * 3 * INDEX);
        }
    }
}
