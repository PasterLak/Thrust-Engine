use super::{BLOCKS, Device, SAMPLERS};
use glow::HasContext;
use std::cell::{Cell, OnceCell};
use std::sync::atomic::Ordering;
use thrust_core::{Error, Result};

pub(crate) struct Program {
    name: String,
    source: Cell<Option<[String; 2]>>,
    parts: OnceCell<Parts>,
    places: OnceCell<Places>,
}

#[derive(Clone, Copy)]
struct Parts {
    raw: glow::Program,
    shaders: [glow::Shader; 2],
}

#[derive(Default)]
pub(super) struct Places {
    pub cascade: Option<glow::UniformLocation>,
    pub morphs: Option<glow::UniformLocation>,
    pub texel: Option<glow::UniformLocation>,
    pub board: Option<glow::UniformLocation>,
    pub lens: Option<glow::UniformLocation>,
    pub paint: Option<glow::UniformLocation>,
}

fn failed(name: &str) -> impl Fn(String) -> Error {
    move |log| Error::new("gl.shader", format!("{name}: {log}"))
}

impl Program {
    pub fn new(name: &str, vertex: String, fragment: String) -> Self {
        Self {
            name: name.into(),
            source: Cell::new(Some([vertex, fragment])),
            parts: OnceCell::new(),
            places: OnceCell::new(),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn is_started(&self) -> bool {
        self.parts.get().is_some()
    }
}

impl Device {
    pub fn program(&self, name: &str, vertex: String, fragment: String) -> Result<Program> {
        let program = Program::new(name, vertex, fragment);
        self.finish_program(&program)?;
        Ok(program)
    }

    pub fn compile_in_parallel(&self, threads: u32) {
        if self.can.parallel_compile {
            unsafe { self.gl.max_shader_compiler_threads(threads) };
        }
    }

    pub fn start_program(&self, program: &Program) -> Result<()> {
        self.parts(program).map(|_| ())
    }

    fn parts(&self, program: &Program) -> Result<Parts> {
        if let Some(parts) = program.parts.get() {
            return Ok(*parts);
        }
        let failed = failed(&program.name);
        let source = program.source.take();
        let [vertex, fragment] = source.ok_or_else(|| failed("it did not start before".into()))?;
        let gl = &self.gl;
        let start = |stage, source: &str| unsafe {
            let shader = gl.create_shader(stage).map_err(&failed)?;
            gl.shader_source(shader, source);
            gl.compile_shader(shader);
            Ok(shader)
        };
        let shaders = [
            start(glow::VERTEX_SHADER, &vertex)?,
            start(glow::FRAGMENT_SHADER, &fragment)?,
        ];
        let raw = unsafe {
            let raw = gl.create_program().map_err(&failed)?;
            for shader in shaders {
                gl.attach_shader(raw, shader);
            }
            gl.link_program(raw);
            raw
        };
        Ok(*program.parts.get_or_init(|| Parts { raw, shaders }))
    }

    pub fn finish_program(&self, program: &Program) -> Result<()> {
        let places = self.link(program)?;
        let _ = program.places.set(places);
        Ok(())
    }

    pub(super) fn places<'a>(&self, program: &'a Program) -> &'a Places {
        program.places.get_or_init(|| {
            self.link(program).unwrap_or_else(|error| {
                self.messages.fetch_add(1, Ordering::Relaxed);
                thrust_platform::log(&error.to_string());
                Places::default()
            })
        })
    }

    pub fn use_program(&self, program: &Program) {
        self.places(program);
        let raw = program.parts.get().map(|parts| parts.raw);
        unsafe { self.gl.use_program(raw) };
    }

    pub fn delete_program(&self, program: Program) {
        let Some(parts) = program.parts.get() else {
            return;
        };
        unsafe {
            if program.places.get().is_none() {
                self.delete_shaders(parts.shaders);
            }
            self.gl.delete_program(parts.raw);
        }
    }

    unsafe fn delete_shaders(&self, shaders: [glow::Shader; 2]) {
        for shader in shaders {
            unsafe { self.gl.delete_shader(shader) };
        }
    }

    fn link(&self, program: &Program) -> Result<Places> {
        let gl = &self.gl;
        let Parts { raw, shaders } = self.parts(program)?;
        unsafe {
            if !gl.get_program_link_status(raw) {
                let broken = |shader: &glow::Shader| !gl.get_shader_compile_status(*shader);
                let log = match shaders.into_iter().find(broken) {
                    Some(shader) => gl.get_shader_info_log(shader),
                    None => gl.get_program_info_log(raw),
                };
                self.delete_shaders(shaders);
                return Err(failed(&program.name)(log));
            }
            for shader in shaders {
                gl.detach_shader(raw, shader);
            }
            self.delete_shaders(shaders);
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
            Ok(Places {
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
