use crate::buffer::Layout;
use crate::context::{Gl, missing};
use bytemuck::Pod;
use glow::HasContext;
use std::ops::Range;
use thrust_core::{Error, Result};

pub struct Mesh {
    array: glow::VertexArray,
    buffers: [glow::Buffer; 2],
    count: u32,
}

impl Mesh {
    pub fn new<V: Pod>(gl: &Gl, layout: &Layout, vertices: &[V], indices: &[u32]) -> Result<Self> {
        layout.check(size_of::<V>())?;
        if indices.iter().any(|&index| index as usize >= vertices.len()) {
            return Err(Error::new("gl.capacity", "an index points past the vertices"));
        }
        unsafe {
            let array = gl.raw.create_vertex_array().map_err(missing("vertex array"))?;
            let points = gl.raw.create_buffer().map_err(missing("vertex buffer"))?;
            let order = gl.raw.create_buffer().map_err(missing("index buffer"))?;
            gl.raw.bind_vertex_array(Some(array));
            for (kind, buffer, bytes) in [
                (glow::ARRAY_BUFFER, points, bytemuck::cast_slice(vertices)),
                (glow::ELEMENT_ARRAY_BUFFER, order, bytemuck::cast_slice(indices)),
            ] {
                gl.raw.bind_buffer(kind, Some(buffer));
                gl.raw.buffer_data_u8_slice(kind, bytes, glow::STATIC_DRAW);
            }
            layout.apply(gl, 0, 0);
            gl.raw.bind_vertex_array(None);
            Ok(Self {
                array,
                buffers: [points, order],
                count: indices.len() as u32,
            })
        }
    }

    pub fn all(&self) -> Range<u32> {
        0..self.count
    }

    pub fn draw(&self, gl: &Gl, range: Range<u32>) {
        debug_assert!(range.end <= self.count);
        unsafe {
            gl.raw.bind_vertex_array(Some(self.array));
            gl.raw.draw_elements(
                glow::TRIANGLES,
                range.len() as i32,
                glow::UNSIGNED_INT,
                range.start as i32 * 4,
            );
        }
    }

    pub fn release(self, gl: &Gl) {
        unsafe {
            gl.raw.delete_vertex_array(self.array);
            for buffer in self.buffers {
                gl.raw.delete_buffer(buffer);
            }
        }
    }
}
