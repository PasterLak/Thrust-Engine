use crate::context::{Gl, missing};
use bytemuck::Pod;
use glow::HasContext;
use std::marker::PhantomData;
use std::ops::Range;
use std::rc::Rc;
use thrust_core::{Error, Result};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Float(u8),
    Unorm8x4,
    Snorm8x4,
}

#[derive(Clone, Copy, Debug)]
pub struct Attribute {
    pub location: u32,
    pub field: Field,
    pub offset: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub attributes: &'static [Attribute],
    pub stride: u32,
}

impl Field {
    fn bytes(self) -> u32 {
        match self {
            Self::Float(count) => u32::from(count) * 4,
            Self::Unorm8x4 | Self::Snorm8x4 => 4,
        }
    }
}

impl Layout {
    pub fn check(&self, size: usize) -> Result<()> {
        let inside = |attribute: &Attribute| attribute.offset + attribute.field.bytes() <= self.stride;
        if self.stride as usize == size && self.attributes.iter().all(inside) {
            Ok(())
        } else {
            Err(Error::new("gl.layout", "attributes do not match the vertex type"))
        }
    }

    pub(crate) fn apply(&self, gl: &Gl, base: usize, divisor: u32) {
        for attribute in self.attributes {
            let (count, kind, normalized) = match attribute.field {
                Field::Float(count) => (i32::from(count), glow::FLOAT, false),
                Field::Unorm8x4 => (4, glow::UNSIGNED_BYTE, true),
                Field::Snorm8x4 => (4, glow::BYTE, true),
            };
            let offset = base as i32 + attribute.offset as i32;
            unsafe {
                gl.raw.enable_vertex_attrib_array(attribute.location);
                gl.raw.vertex_attrib_pointer_f32(
                    attribute.location,
                    count,
                    kind,
                    normalized,
                    self.stride as i32,
                    offset,
                );
                gl.raw.vertex_attrib_divisor(attribute.location, divisor);
            }
        }
    }
}

pub struct IndexBuffer {
    raw: glow::Buffer,
    len: u32,
}

impl IndexBuffer {
    pub fn new(gl: &Gl, indices: &[u16]) -> Result<Rc<Self>> {
        unsafe {
            let raw = gl.raw.create_buffer().map_err(missing("index buffer"))?;
            gl.raw.bind_vertex_array(None);
            gl.raw.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(raw));
            gl.raw.buffer_data_u8_slice(
                glow::ELEMENT_ARRAY_BUFFER,
                bytemuck::cast_slice(indices),
                glow::STATIC_DRAW,
            );
            Ok(Rc::new(Self {
                raw,
                len: indices.len() as u32,
            }))
        }
    }
}

pub struct Geometry<V> {
    array: glow::VertexArray,
    vertices: glow::Buffer,
    indices: Rc<IndexBuffer>,
    capacity: usize,
    vertex: PhantomData<V>,
}

impl<V: Pod> Geometry<V> {
    pub fn new(gl: &Gl, layout: &Layout, vertices: &[V], indices: &[u16]) -> Result<Self> {
        let geometry = Self::empty(gl, layout, vertices.len(), IndexBuffer::new(gl, indices)?)?;
        geometry.write(gl, vertices)?;
        Ok(geometry)
    }

    pub fn empty(gl: &Gl, layout: &Layout, capacity: usize, indices: Rc<IndexBuffer>) -> Result<Self> {
        layout.check(size_of::<V>())?;
        unsafe {
            let array = gl.raw.create_vertex_array().map_err(missing("vertex array"))?;
            let vertices = gl.raw.create_buffer().map_err(missing("vertex buffer"))?;
            gl.raw.bind_vertex_array(Some(array));
            gl.raw.bind_buffer(glow::ARRAY_BUFFER, Some(vertices));
            gl.raw.buffer_data_size(
                glow::ARRAY_BUFFER,
                (capacity * size_of::<V>()) as i32,
                glow::STATIC_DRAW,
            );
            gl.raw.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(indices.raw));
            layout.apply(gl, 0, 0);
            gl.raw.bind_vertex_array(None);
            Ok(Self {
                array,
                vertices,
                indices,
                capacity,
                vertex: PhantomData,
            })
        }
    }

    pub fn write(&self, gl: &Gl, vertices: &[V]) -> Result<()> {
        if vertices.len() > self.capacity {
            return Err(Error::new("gl.capacity", "more vertices than the buffer holds"));
        }
        unsafe {
            gl.raw.bind_buffer(glow::ARRAY_BUFFER, Some(self.vertices));
            gl.raw
                .buffer_sub_data_u8_slice(glow::ARRAY_BUFFER, 0, bytemuck::cast_slice(vertices));
        }
        Ok(())
    }

    pub fn all(&self) -> Range<u32> {
        0..self.indices.len
    }

    pub fn draw(&self, gl: &Gl, range: Range<u32>) {
        debug_assert!(range.end <= self.indices.len);
        unsafe {
            gl.raw.bind_vertex_array(Some(self.array));
            gl.raw.draw_elements(
                glow::TRIANGLES,
                range.len() as i32,
                glow::UNSIGNED_SHORT,
                range.start as i32 * 2,
            );
        }
    }

    pub fn draw_instances<I: Pod>(&self, gl: &Gl, instances: &Instances<I>, range: Range<usize>) {
        let range = range.start..range.end.min(instances.len);
        if range.is_empty() {
            return;
        }
        unsafe {
            gl.raw.bind_vertex_array(Some(self.array));
            gl.raw.bind_buffer(glow::ARRAY_BUFFER, Some(instances.raw));
            instances.layout.apply(gl, range.start * size_of::<I>(), 1);
            gl.raw.draw_elements_instanced(
                glow::TRIANGLES,
                self.indices.len as i32,
                glow::UNSIGNED_SHORT,
                0,
                range.len() as i32,
            );
        }
    }
}

pub struct Instances<I> {
    raw: glow::Buffer,
    layout: Layout,
    capacity: usize,
    len: usize,
    instance: PhantomData<I>,
}

impl<I: Pod> Instances<I> {
    pub fn new(gl: &Gl, layout: &Layout, capacity: usize) -> Result<Self> {
        layout.check(size_of::<I>())?;
        let raw = unsafe { gl.raw.create_buffer() }.map_err(missing("instance buffer"))?;
        let instances = Self {
            raw,
            layout: *layout,
            capacity,
            len: 0,
            instance: PhantomData,
        };
        instances.renew(gl);
        Ok(instances)
    }

    fn renew(&self, gl: &Gl) {
        unsafe {
            gl.raw.bind_buffer(glow::ARRAY_BUFFER, Some(self.raw));
            gl.raw.buffer_data_size(
                glow::ARRAY_BUFFER,
                (self.capacity * size_of::<I>()) as i32,
                glow::STREAM_DRAW,
            );
        }
    }

    pub fn write(&mut self, gl: &Gl, instances: &[I]) {
        self.len = instances.len().min(self.capacity);
        if self.len == 0 {
            return;
        }
        self.renew(gl);
        let bytes = bytemuck::cast_slice(&instances[..self.len]);
        unsafe { gl.raw.buffer_sub_data_u8_slice(glow::ARRAY_BUFFER, 0, bytes) };
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

pub struct UniformBuffer<T> {
    raw: glow::Buffer,
    value: PhantomData<T>,
}

impl<T: Pod> UniformBuffer<T> {
    pub fn new(gl: &Gl) -> Result<Self> {
        let raw = unsafe { gl.raw.create_buffer() }.map_err(missing("uniform buffer"))?;
        Ok(Self {
            raw,
            value: PhantomData,
        })
    }

    pub fn write(&self, gl: &Gl, value: &T) {
        unsafe {
            gl.raw.bind_buffer(glow::UNIFORM_BUFFER, Some(self.raw));
            gl.raw
                .buffer_data_u8_slice(glow::UNIFORM_BUFFER, bytemuck::bytes_of(value), glow::STREAM_DRAW);
        }
    }

    pub fn bind(&self, gl: &Gl, slot: u32) {
        unsafe {
            gl.raw
                .bind_buffer_base(glow::UNIFORM_BUFFER, slot, Some(self.raw))
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAYOUT: Layout = Layout {
        attributes: &[
            Attribute {
                location: 0,
                field: Field::Float(3),
                offset: 0,
            },
            Attribute {
                location: 1,
                field: Field::Unorm8x4,
                offset: 12,
            },
        ],
        stride: 16,
    };

    #[test]
    fn layouts_must_cover_the_vertex_type() {
        assert!(LAYOUT.check(16).is_ok());
        assert!(LAYOUT.check(20).is_err());
        let short = Layout { stride: 12, ..LAYOUT };
        assert!(short.check(12).is_err());
    }
}
