use crate::context::{Gl, Raster, missing};
use crate::target::Texture;
use glow::HasContext;
use thrust_core::{Error, Result};

const HEADER: &str = "#version 330 core\n";

pub struct Program {
    raw: glow::Program,
    params: Option<glow::UniformLocation>,
}

fn compile(gl: &Gl, name: &str, kind: u32, parts: &[&str]) -> Result<glow::Shader> {
    let source: String = std::iter::once(HEADER).chain(parts.iter().copied()).collect();
    unsafe {
        let shader = gl.raw.create_shader(kind).map_err(missing("shader"))?;
        gl.raw.shader_source(shader, &source);
        gl.raw.compile_shader(shader);
        if gl.raw.get_shader_compile_status(shader) {
            return Ok(shader);
        }
        let log = gl.raw.get_shader_info_log(shader);
        gl.raw.delete_shader(shader);
        Err(Error::new("gl.shader", format!("{name}: {log}")))
    }
}

impl Program {
    pub fn new(
        gl: &Gl,
        name: &str,
        vertex: &[&str],
        fragment: &[&str],
        blocks: &[&str],
        samplers: &[&str],
    ) -> Result<Self> {
        let vertex = compile(gl, name, glow::VERTEX_SHADER, vertex)?;
        let fragment = compile(gl, name, glow::FRAGMENT_SHADER, fragment)?;
        unsafe {
            let raw = gl.raw.create_program().map_err(missing("program"))?;
            for shader in [vertex, fragment] {
                gl.raw.attach_shader(raw, shader);
            }
            gl.raw.link_program(raw);
            for shader in [vertex, fragment] {
                gl.raw.detach_shader(raw, shader);
                gl.raw.delete_shader(shader);
            }
            if !gl.raw.get_program_link_status(raw) {
                let log = gl.raw.get_program_info_log(raw);
                gl.raw.delete_program(raw);
                return Err(Error::new("gl.link", format!("{name}: {log}")));
            }
            gl.raw.use_program(Some(raw));
            for (slot, block) in blocks.iter().enumerate() {
                if let Some(index) = gl.raw.get_uniform_block_index(raw, block) {
                    gl.raw.uniform_block_binding(raw, index, slot as u32);
                }
            }
            for (unit, sampler) in samplers.iter().enumerate() {
                if let Some(place) = gl.raw.get_uniform_location(raw, sampler) {
                    gl.raw.uniform_1_i32(Some(&place), unit as i32);
                }
            }
            Ok(Self {
                raw,
                params: gl.raw.get_uniform_location(raw, "params"),
            })
        }
    }

    pub fn release(self, gl: &Gl) {
        unsafe { gl.raw.delete_program(self.raw) };
    }

    pub fn bind(&self, gl: &Gl, raster: Raster, textures: &[&Texture]) {
        gl.set_raster(raster);
        unsafe {
            gl.raw.use_program(Some(self.raw));
            for (unit, texture) in textures.iter().enumerate() {
                gl.raw.active_texture(glow::TEXTURE0 + unit as u32);
                gl.raw.bind_texture(glow::TEXTURE_2D, Some(texture.raw));
            }
        }
    }

    pub fn params(&self, gl: &Gl, values: &[[f32; 4]]) {
        if let Some(place) = &self.params {
            unsafe {
                gl.raw
                    .uniform_4_f32_slice(Some(place), bytemuck::cast_slice(values));
            }
        }
    }
}
