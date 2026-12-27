use super::{Attribute, Buffer, Device, Format, Target, Unit, WEB};
use crate::texture::Texture;
use glow::HasContext;

const GPU_DISJOINT: u32 = 0x8FBB;

impl Device {
    pub fn begin(&self, target: Option<&Target>, size: [u32; 2], clear_color: bool, clear_depth: bool) {
        unsafe {
            self.gl
                .bind_framebuffer(glow::FRAMEBUFFER, target.map(|target| target.framebuffer));
            self.gl.viewport(0, 0, size[0] as i32, size[1] as i32);
            let color = if clear_color { glow::COLOR_BUFFER_BIT } else { 0 };
            let depth = if clear_depth { glow::DEPTH_BUFFER_BIT } else { 0 };
            if color | depth != 0 {
                self.gl.depth_mask(true);
                self.gl.clear(color | depth);
            }
        }
    }

    pub fn clear_depth(&self) {
        unsafe {
            self.gl.depth_mask(true);
            self.gl.clear(glow::DEPTH_BUFFER_BIT);
        }
    }

    pub fn resolve(&self, from: &Target, to: &Target, size: [u32; 2]) {
        let [width, height] = size.map(|side| side as i32);
        unsafe {
            self.gl
                .bind_framebuffer(glow::READ_FRAMEBUFFER, Some(from.framebuffer));
            self.gl
                .bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(to.framebuffer));
            let (mask, filter) = (glow::COLOR_BUFFER_BIT, glow::NEAREST);
            self.gl
                .blit_framebuffer(0, 0, width, height, 0, 0, width, height, mask, filter);
        }
    }

    pub fn copy_depth(&self, from: &Target, to: &Target, size: [u32; 2]) {
        let [width, height] = size.map(|side| side as i32);
        unsafe {
            self.gl
                .bind_framebuffer(glow::READ_FRAMEBUFFER, Some(from.framebuffer));
            self.gl
                .bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(to.framebuffer));
            let (mask, filter) = (glow::DEPTH_BUFFER_BIT, glow::NEAREST);
            self.gl
                .blit_framebuffer(0, 0, width, height, 0, 0, width, height, mask, filter);
        }
    }

    pub fn copy_picture(&self, from: &Target, to: &Texture, [width, height]: [u32; 2]) {
        self.bind_texture(Unit::Source, to);
        unsafe {
            self.gl
                .bind_framebuffer(glow::READ_FRAMEBUFFER, Some(from.framebuffer));
            self.gl
                .copy_tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, 0, 0, width as i32, height as i32);
        }
    }

    pub fn discard(&self, target: &Target, color: bool) {
        if !self.can.invalidate {
            return;
        }
        let parts = [glow::DEPTH_ATTACHMENT, glow::COLOR_ATTACHMENT0];
        unsafe {
            self.gl
                .bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
            self.gl
                .invalidate_framebuffer(glow::FRAMEBUFFER, &parts[..1 + usize::from(color)]);
        }
    }

    pub fn depth_state(&self, test: bool, write: bool, offset: Option<[f32; 2]>) {
        let gl = &self.gl;
        unsafe {
            if test {
                gl.enable(glow::DEPTH_TEST);
                gl.depth_func(glow::LEQUAL);
            } else {
                gl.disable(glow::DEPTH_TEST);
            }
            gl.depth_mask(write);
            match offset {
                Some([slope, units]) => {
                    gl.enable(glow::POLYGON_OFFSET_FILL);
                    gl.polygon_offset(slope, units);
                }
                None => gl.disable(glow::POLYGON_OFFSET_FILL),
            }
        }
    }

    pub fn blend_with(&self, source: u32, below: u32) {
        unsafe {
            self.gl.enable(glow::BLEND);
            self.gl.blend_func(source, below);
        }
    }

    pub fn scissor(&self, window: Option<[i32; 4]>) {
        unsafe {
            match window {
                Some([x, y, width, height]) => {
                    self.gl.enable(glow::SCISSOR_TEST);
                    self.gl.scissor(x, y, width, height);
                }
                None => self.gl.disable(glow::SCISSOR_TEST),
            }
        }
    }

    pub fn set_instance(&self, slot: u32, instance: u32) {
        unsafe { self.gl.vertex_attrib_4_u32(slot, instance, 0, 0, 0) };
    }

    pub fn draw_strips(&self, corners: i32, count: u32) {
        unsafe {
            self.gl
                .draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, corners, count as i32);
        }
    }

    pub fn write_color(&self, on: bool) {
        unsafe { self.gl.color_mask(on, on, on, on) };
    }

    pub fn blend_over(&self) {
        unsafe {
            self.gl.enable(glow::BLEND);
            self.gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
        }
    }

    pub fn blend(&self, on: bool) {
        unsafe {
            if on {
                self.gl.enable(glow::BLEND);
                self.gl.blend_func_separate(
                    glow::SRC_ALPHA,
                    glow::ONE_MINUS_SRC_ALPHA,
                    glow::ONE,
                    glow::ONE_MINUS_SRC_ALPHA,
                );
            } else {
                self.gl.disable(glow::BLEND);
            }
        }
    }

    pub fn attribute(&self, buffer: &Buffer, attribute: &Attribute) {
        let (slot, count, stride) = (attribute.slot, attribute.count, attribute.stride);
        let offset = attribute.offset as i32;
        let gl = &self.gl;
        unsafe {
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffer.raw));
            gl.enable_vertex_attrib_array(slot);
            match attribute.format {
                Format::Float => {
                    gl.vertex_attrib_pointer_f32(slot, count, glow::FLOAT, false, stride, offset)
                }
                Format::SignedUnit16 => {
                    gl.vertex_attrib_pointer_f32(slot, count, glow::SHORT, true, stride, offset);
                }
                Format::Unit16 => {
                    gl.vertex_attrib_pointer_f32(slot, count, glow::UNSIGNED_SHORT, true, stride, offset);
                }
                Format::Integer16 => {
                    gl.vertex_attrib_pointer_i32(slot, count, glow::UNSIGNED_SHORT, stride, offset);
                }
                Format::Integer32 => {
                    gl.vertex_attrib_pointer_i32(slot, count, glow::UNSIGNED_INT, stride, offset);
                }
            }
            gl.vertex_attrib_divisor(slot, u32::from(attribute.per_instance));
        }
    }

    pub fn without_attributes(&self, slots: std::ops::Range<u32>) {
        for slot in slots {
            unsafe { self.gl.disable_vertex_attrib_array(slot) };
        }
    }

    pub fn bind_indices(&self, buffer: &Buffer) {
        unsafe {
            self.gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(buffer.raw));
        }
    }

    pub fn draw_indexed(&self, indices: u32, offset: usize, wide: bool, instances: u32) {
        let kind = if wide {
            glow::UNSIGNED_INT
        } else {
            glow::UNSIGNED_SHORT
        };
        unsafe {
            self.gl.draw_elements_instanced(
                glow::TRIANGLES,
                indices as i32,
                kind,
                offset as i32,
                instances as i32,
            );
        }
    }

    pub fn draw_quad(&self) {
        unsafe { self.gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4) };
    }

    pub fn draw_screen(&self) {
        unsafe { self.gl.draw_arrays(glow::TRIANGLES, 0, 3) };
    }

    pub fn read_picture(&self, target: &Target, [width, height]: [u32; 2]) -> Vec<u8> {
        let row = width as usize * 4;
        let mut pixels = vec![0; row * height as usize];
        let talks = self.gl.supports_debug();
        unsafe {
            if talks {
                self.gl.disable(glow::DEBUG_OUTPUT);
            }
            self.gl
                .bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
            let output = glow::PixelPackData::Slice(Some(&mut pixels));
            let (width, height) = (width as i32, height as i32);
            self.gl
                .read_pixels(0, 0, width, height, glow::RGBA, glow::UNSIGNED_BYTE, output);
            if talks {
                self.gl.enable(glow::DEBUG_OUTPUT);
            }
        }
        let half = height as usize / 2;
        let (top, bottom) = pixels.split_at_mut(half * row);
        for (upper, lower) in top.chunks_mut(row).zip(bottom.chunks_mut(row).rev()) {
            upper.swap_with_slice(lower);
        }
        for alpha in pixels.iter_mut().skip(3).step_by(4) {
            *alpha = 255;
        }
        pixels
    }

    pub fn start_timer(&self) {
        if !self.queries.is_empty() {
            let query = self.queries[self.asked.get() % self.queries.len()];
            unsafe { self.gl.begin_query(glow::TIME_ELAPSED, query) };
        }
    }

    pub fn stop_timer(&self) {
        if !self.queries.is_empty() {
            unsafe { self.gl.end_query(glow::TIME_ELAPSED) };
            self.asked.set(self.asked.get() + 1);
        }
    }

    pub fn timer(&self) -> Option<f32> {
        let mut latest = None;
        while self.answered.get() < self.asked.get() {
            let query = self.queries[self.answered.get() % self.queries.len()];
            let full = self.asked.get() - self.answered.get() >= self.queries.len();
            unsafe {
                if (WEB || !full)
                    && self
                        .gl
                        .get_query_parameter_u32(query, glow::QUERY_RESULT_AVAILABLE)
                        == 0
                {
                    if !full {
                        break;
                    }
                    self.answered.set(self.answered.get() + 1);
                    continue;
                }
                let time = if self.can.embedded {
                    u64::from(self.gl.get_query_parameter_u32(query, glow::QUERY_RESULT))
                } else {
                    self.gl.get_query_parameter_u64(query, glow::QUERY_RESULT)
                };
                latest = Some(time as f32 * 1e-6);
            }
            self.answered.set(self.answered.get() + 1);
        }
        let checked = self.can.embedded && !cfg!(target_family = "wasm");
        if checked && latest.is_some() && unsafe { self.gl.get_parameter_i32(GPU_DISJOINT) } != 0 {
            return None;
        }
        latest
    }
}
