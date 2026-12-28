use crate::buffer::Layout;
use crate::context::{Gl, missing};
use bytemuck::Pod;
use glow::HasContext;
use std::marker::PhantomData;
use std::ops::Range;
use thrust_core::{Error, Ranges, Result};

const INDEX: u32 = 4;

#[derive(Clone, Copy, Debug)]
pub struct PoolLimits {
    pub vertices: [u32; 2],
    pub indices: [u32; 2],
}

#[derive(Debug, Default)]
pub struct Piece {
    vertices: Range<u32>,
    indices: Range<u32>,
}

impl Piece {
    pub fn index_count(&self) -> u32 {
        self.indices.len() as u32
    }
}

struct Store {
    raw: glow::Buffer,
    ranges: Ranges,
    unit: u32,
    least: u32,
    most: u32,
}

impl Store {
    fn new(gl: &Gl, unit: u32, [start, most]: [u32; 2]) -> Result<Self> {
        let store = Self {
            raw: unsafe { gl.raw.create_buffer() }.map_err(missing("pool buffer"))?,
            ranges: Ranges::new(u64::from(start)),
            unit,
            least: start,
            most,
        };
        store.reserve(gl, store.raw, start);
        Ok(store)
    }

    fn reserve(&self, gl: &Gl, raw: glow::Buffer, size: u32) {
        unsafe {
            gl.raw.bind_buffer(glow::COPY_WRITE_BUFFER, Some(raw));
            gl.raw.buffer_data_size(
                glow::COPY_WRITE_BUFFER,
                (size * self.unit) as i32,
                glow::STATIC_DRAW,
            );
        }
    }

    fn span(&mut self, len: u32) -> Option<Range<u32>> {
        let start = self.ranges.take(u64::from(len), 1)? as u32;
        Some(start..start + len)
    }

    fn give(&mut self, span: Range<u32>) {
        self.ranges.give(u64::from(span.start), span.len() as u64);
    }

    fn used_bytes(&self) -> u64 {
        self.ranges.used() * u64::from(self.unit)
    }

    fn held_bytes(&self) -> u64 {
        self.ranges.size() * u64::from(self.unit)
    }

    fn take(&mut self, gl: &Gl, len: u32) -> Result<(Range<u32>, bool)> {
        if let Some(span) = self.span(len) {
            return Ok((span, false));
        }
        let old = self.ranges.size() as u32;
        let size = (old + len).max(old.saturating_add(old / 4)).min(self.most);
        if size < old + len {
            return Err(Error::new("gl.capacity", "the mesh pool is full"));
        }
        let raw = unsafe { gl.raw.create_buffer() }.map_err(missing("pool buffer"))?;
        self.reserve(gl, raw, size);
        unsafe {
            gl.raw.bind_buffer(glow::COPY_READ_BUFFER, Some(self.raw));
            gl.raw.copy_buffer_sub_data(
                glow::COPY_READ_BUFFER,
                glow::COPY_WRITE_BUFFER,
                0,
                0,
                (old * self.unit) as i32,
            );
            gl.raw.bind_buffer(glow::COPY_READ_BUFFER, None);
            gl.raw.delete_buffer(self.raw);
        }
        self.raw = raw;
        self.ranges.grow(u64::from(size));
        let span = self
            .span(len)
            .ok_or_else(|| Error::new("gl.capacity", "the mesh pool did not grow"))?;
        Ok((span, true))
    }

    fn is_loose(&self) -> bool {
        let size = self.ranges.size();
        size > u64::from(self.least) * 2 && self.ranges.used() < size / 2
    }

    fn tighten<'a>(&mut self, gl: &Gl, held: impl Iterator<Item = &'a mut Range<u32>>) -> Result<()> {
        let used = self.ranges.used() as u32;
        let size = (used + used / 4).max(self.least);
        let raw = unsafe { gl.raw.create_buffer() }.map_err(missing("pool buffer"))?;
        self.reserve(gl, raw, size);
        self.ranges = Ranges::new(u64::from(size));
        unsafe { gl.raw.bind_buffer(glow::COPY_READ_BUFFER, Some(self.raw)) };
        for span in held.filter(|span| span.start < span.end) {
            let place = self
                .span(span.len() as u32)
                .ok_or_else(|| Error::new("gl.capacity", "a mesh is not from this pool"))?;
            unsafe {
                gl.raw.copy_buffer_sub_data(
                    glow::COPY_READ_BUFFER,
                    glow::COPY_WRITE_BUFFER,
                    (span.start * self.unit) as i32,
                    (place.start * self.unit) as i32,
                    (span.len() as u32 * self.unit) as i32,
                );
            }
            *span = place;
        }
        unsafe {
            gl.raw.bind_buffer(glow::COPY_READ_BUFFER, None);
            gl.raw.bind_buffer(glow::COPY_WRITE_BUFFER, None);
            gl.raw.delete_buffer(self.raw);
        }
        self.raw = raw;
        Ok(())
    }

    fn write(&self, gl: &Gl, start: u32, bytes: &[u8]) {
        unsafe {
            gl.raw.bind_buffer(glow::COPY_WRITE_BUFFER, Some(self.raw));
            gl.raw
                .buffer_sub_data_u8_slice(glow::COPY_WRITE_BUFFER, (start * self.unit) as i32, bytes);
            gl.raw.bind_buffer(glow::COPY_WRITE_BUFFER, None);
        }
    }
}

pub struct MeshPool<V, I> {
    array: glow::VertexArray,
    vertices: Store,
    indices: Store,
    instances: glow::Buffer,
    layouts: [Layout; 2],
    any_instance: bool,
    types: PhantomData<(V, I)>,
}

impl<V: Pod, I: Pod> MeshPool<V, I> {
    pub fn new(gl: &Gl, vertex: Layout, instance: Layout, limits: PoolLimits) -> Result<Self> {
        vertex.check(size_of::<V>())?;
        instance.check(size_of::<I>())?;
        let version = gl.raw.version();
        let pool = Self {
            array: unsafe { gl.raw.create_vertex_array() }.map_err(missing("vertex array"))?,
            vertices: Store::new(gl, size_of::<V>() as u32, limits.vertices)?,
            indices: Store::new(gl, INDEX, limits.indices)?,
            instances: unsafe { gl.raw.create_buffer() }.map_err(missing("instance buffer"))?,
            layouts: [vertex, instance],
            any_instance: (version.major, version.minor) >= (4, 2)
                || gl.raw.supported_extensions().contains("GL_ARB_base_instance"),
            types: PhantomData,
        };
        pool.connect(gl);
        Ok(pool)
    }

    pub fn without_base_instance(mut self) -> Self {
        self.any_instance = false;
        self
    }

    fn connect(&self, gl: &Gl) {
        unsafe {
            gl.raw.bind_vertex_array(Some(self.array));
            gl.raw
                .bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.indices.raw));
            gl.raw.bind_buffer(glow::ARRAY_BUFFER, Some(self.vertices.raw));
            self.layouts[0].apply(gl, 0, 0);
            gl.raw.bind_buffer(glow::ARRAY_BUFFER, Some(self.instances));
            self.layouts[1].apply(gl, 0, 1);
            gl.raw.bind_vertex_array(None);
            gl.raw.bind_buffer(glow::ARRAY_BUFFER, None);
        }
    }

    pub fn add(&mut self, gl: &Gl, vertices: &[V], indices: &[u32]) -> Result<Piece> {
        if indices.iter().any(|&index| index as usize >= vertices.len()) {
            return Err(Error::new("gl.capacity", "an index points past the vertices"));
        }
        let (points, points_moved) = self.vertices.take(gl, vertices.len() as u32)?;
        let (order, order_moved) = match self.indices.take(gl, indices.len() as u32) {
            Ok(taken) => taken,
            Err(error) => {
                self.vertices.give(points);
                return Err(error);
            }
        };
        if points_moved || order_moved {
            self.connect(gl);
        }
        if !points.is_empty() {
            self.vertices
                .write(gl, points.start, bytemuck::cast_slice(vertices));
        }
        if !order.is_empty() {
            self.indices.write(gl, order.start, bytemuck::cast_slice(indices));
        }
        Ok(Piece {
            vertices: points,
            indices: order,
        })
    }

    pub fn remove(&mut self, piece: Piece) {
        self.vertices.give(piece.vertices);
        self.indices.give(piece.indices);
    }

    pub fn is_loose(&self) -> bool {
        self.vertices.is_loose() || self.indices.is_loose()
    }

    pub fn tighten(&mut self, gl: &Gl, mut pieces: Vec<&mut Piece>) -> Result<()> {
        self.vertices
            .tighten(gl, pieces.iter_mut().map(|piece| &mut piece.vertices))?;
        self.indices
            .tighten(gl, pieces.iter_mut().map(|piece| &mut piece.indices))?;
        self.connect(gl);
        Ok(())
    }

    pub fn used_bytes(&self) -> u64 {
        self.vertices.used_bytes() + self.indices.used_bytes()
    }

    pub fn held_bytes(&self) -> u64 {
        self.vertices.held_bytes() + self.indices.held_bytes()
    }

    pub fn set_instances(&self, gl: &Gl, instances: &[I]) {
        unsafe {
            gl.raw.bind_buffer(glow::COPY_WRITE_BUFFER, Some(self.instances));
            gl.raw.buffer_data_u8_slice(
                glow::COPY_WRITE_BUFFER,
                bytemuck::cast_slice(instances),
                glow::STREAM_DRAW,
            );
            gl.raw.bind_buffer(glow::COPY_WRITE_BUFFER, None);
        }
    }

    pub fn draw<'a>(&self, gl: &Gl, pieces: impl Iterator<Item = (&'a Piece, u32)>) -> u32 {
        self.draw_parts(
            gl,
            pieces.map(|(piece, instance)| (piece, 0..piece.index_count(), instance)),
        )
    }

    pub fn draw_parts<'a>(&self, gl: &Gl, parts: impl Iterator<Item = (&'a Piece, Range<u32>, u32)>) -> u32 {
        let mut calls = 0;
        let mut placed = None;
        unsafe {
            gl.raw.bind_vertex_array(Some(self.array));
            if !self.any_instance {
                gl.raw.bind_buffer(glow::ARRAY_BUFFER, Some(self.instances));
            }
            for (piece, part, instance) in parts {
                let end = part.end.min(piece.index_count());
                if part.start >= end {
                    continue;
                }
                calls += 1;
                let count = (end - part.start) as i32;
                let offset = ((piece.indices.start + part.start) * INDEX) as i32;
                let base = piece.vertices.start as i32;
                if self.any_instance {
                    gl.raw.draw_elements_instanced_base_vertex_base_instance(
                        glow::TRIANGLES,
                        count,
                        glow::UNSIGNED_INT,
                        offset,
                        1,
                        base,
                        instance,
                    );
                } else {
                    if placed != Some(instance) {
                        self.layouts[1].apply(gl, instance as usize * size_of::<I>(), 1);
                        placed = Some(instance);
                    }
                    gl.raw.draw_elements_instanced_base_vertex(
                        glow::TRIANGLES,
                        count,
                        glow::UNSIGNED_INT,
                        offset,
                        1,
                        base,
                    );
                }
            }
            gl.raw.bind_vertex_array(None);
            if !self.any_instance {
                gl.raw.bind_buffer(glow::ARRAY_BUFFER, None);
            }
        }
        calls
    }

    pub fn release(self, gl: &Gl) {
        unsafe {
            gl.raw.delete_vertex_array(self.array);
            for buffer in [self.vertices.raw, self.indices.raw, self.instances] {
                gl.raw.delete_buffer(buffer);
            }
        }
    }
}
