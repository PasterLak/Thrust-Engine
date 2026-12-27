use super::crew::{Slot, Stage};
use super::{BLOCKS, Device, SAMPLERS};
use glow::HasContext;
use std::cell::OnceCell;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use thrust_core::{Error, Result};

pub(crate) struct Program {
    name: String,
    pub(super) slot: Arc<Slot>,
    parts: OnceCell<Parts>,
    places: OnceCell<Places>,
}

#[derive(Clone, Copy)]
pub(super) struct Parts {
    raw: glow::Program,
    shaders: Option<[glow::Shader; 2]>,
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

type Outcome = std::result::Result<Parts, String>;

fn failed(name: &str) -> impl Fn(String) -> Error {
    move |log| Error::new("gl.shader", format!("{name}: {log}"))
}

pub(super) fn begin(gl: &glow::Context, [vertex, fragment]: &[String; 2]) -> Outcome {
    let start = |stage, source: &str| unsafe {
        let shader = gl.create_shader(stage)?;
        gl.shader_source(shader, source);
        gl.compile_shader(shader);
        Ok::<_, String>(shader)
    };
    let shaders = [
        start(glow::VERTEX_SHADER, vertex)?,
        start(glow::FRAGMENT_SHADER, fragment)?,
    ];
    unsafe {
        let raw = gl.create_program()?;
        for shader in shaders {
            gl.attach_shader(raw, shader);
        }
        gl.link_program(raw);
        Ok(Parts {
            raw,
            shaders: Some(shaders),
        })
    }
}

pub(super) fn link_result(gl: &glow::Context, Parts { raw, shaders }: Parts) -> Outcome {
    let done = Parts { raw, shaders: None };
    let Some(shaders) = shaders else {
        return Ok(done);
    };
    unsafe {
        if !gl.get_program_link_status(raw) {
            let broken = |shader: &glow::Shader| !gl.get_shader_compile_status(*shader);
            let log = match shaders.into_iter().find(broken) {
                Some(shader) => gl.get_shader_info_log(shader),
                None => gl.get_program_info_log(raw),
            };
            delete_shaders(gl, shaders);
            return Err(log);
        }
        for shader in shaders {
            gl.detach_shader(raw, shader);
        }
        delete_shaders(gl, shaders);
    }
    Ok(done)
}

unsafe fn delete_shaders(gl: &glow::Context, shaders: [glow::Shader; 2]) {
    for shader in shaders {
        unsafe { gl.delete_shader(shader) };
    }
}

impl Program {
    pub fn new(name: &str, vertex: String, fragment: String) -> Self {
        Self {
            name: name.into(),
            slot: Slot::new([vertex, fragment]),
            parts: OnceCell::new(),
            places: OnceCell::new(),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn is_started(&self) -> bool {
        self.parts.get().is_some() || !self.slot.is_waiting()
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
        let parts = match program.slot.take() {
            Stage::Waiting(source) => begin(&self.gl, &source),
            Stage::Built(parts) => parts,
            Stage::InWork | Stage::Gone => Err("it did not start before".into()),
        };
        let parts = parts.map_err(failed(&program.name))?;
        Ok(*program.parts.get_or_init(|| parts))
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
        let parts = match program.parts.get() {
            Some(parts) => *parts,
            None => match program.slot.take() {
                Stage::Built(Ok(parts)) => parts,
                _ => return,
            },
        };
        unsafe {
            if let (Some(shaders), None) = (parts.shaders, program.places.get()) {
                delete_shaders(&self.gl, shaders);
            }
            self.gl.delete_program(parts.raw);
        }
    }

    fn link(&self, program: &Program) -> Result<Places> {
        let gl = &self.gl;
        let parts = link_result(gl, self.parts(program)?).map_err(failed(&program.name))?;
        let raw = parts.raw;
        unsafe {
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
