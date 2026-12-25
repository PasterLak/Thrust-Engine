use super::{BLOCKS, Device, Program, SAMPLERS};
use glow::HasContext;
use thrust_core::{Error, Result};

pub(crate) struct Started {
    raw: glow::Program,
    shaders: [glow::Shader; 2],
}

fn failed(name: &str) -> impl Fn(String) -> Error {
    move |log| Error::new("gl.shader", format!("{name}: {log}"))
}

impl Device {
    pub fn program(&self, name: &str, vertex: &str, fragment: &str) -> Result<Program> {
        self.finish_program(name, self.start_program(name, vertex, fragment)?)
    }

    pub fn start_program(&self, name: &str, vertex: &str, fragment: &str) -> Result<Started> {
        let gl = &self.gl;
        let start = |stage, source| unsafe {
            let shader = gl.create_shader(stage).map_err(failed(name))?;
            gl.shader_source(shader, source);
            gl.compile_shader(shader);
            Ok(shader)
        };
        let shaders = [
            start(glow::VERTEX_SHADER, vertex)?,
            start(glow::FRAGMENT_SHADER, fragment)?,
        ];
        let raw = unsafe {
            let raw = gl.create_program().map_err(failed(name))?;
            for shader in shaders {
                gl.attach_shader(raw, shader);
            }
            gl.link_program(raw);
            raw
        };
        Ok(Started { raw, shaders })
    }

    pub fn finish_program(&self, name: &str, started: Started) -> Result<Program> {
        let Started { raw, shaders } = started;
        let failed = failed(name);
        let gl = &self.gl;
        unsafe {
            if !gl.get_program_link_status(raw) {
                let broken = shaders
                    .into_iter()
                    .find(|shader| !gl.get_shader_compile_status(*shader));
                let log = match broken {
                    Some(shader) => gl.get_shader_info_log(shader),
                    None => gl.get_program_info_log(raw),
                };
                shaders.into_iter().for_each(|shader| gl.delete_shader(shader));
                gl.delete_program(raw);
                return Err(failed(log));
            }
            shaders.into_iter().for_each(|shader| gl.delete_shader(shader));
            gl.use_program(Some(raw));
            for (binding, block) in BLOCKS.iter().enumerate() {
                if let Some(index) = gl.get_uniform_block_index(raw, block) {
                    gl.uniform_block_binding(raw, index, binding as u32);
                }
            }
            for (unit, sampler) in SAMPLERS.iter().enumerate() {
                if let Some(place) = gl.get_uniform_location(raw, sampler) {
                    gl.uniform_1_i32(Some(&place), unit as i32);
                }
            }
            Ok(Program {
                raw,
                cascade: gl.get_uniform_location(raw, "cascade"),
                morphs: gl.get_uniform_location(raw, "morphs"),
                texel: gl.get_uniform_location(raw, "texel"),
                board: gl.get_uniform_location(raw, "board"),
                lens: gl.get_uniform_location(raw, "lens"),
                paint: gl.get_uniform_location(raw, "paint"),
            })
        }
    }
}
