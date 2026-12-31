#![allow(unsafe_code)]

mod crew;
mod drawing;
mod images;
mod programs;
mod tiles;

pub(crate) use crew::Crew;
use glow::HasContext;
pub(crate) use programs::Program;
use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use thrust_asset::TextureCoding;
use thrust_core::math::Mat4;
use thrust_core::{Error, Result};
use thrust_platform::{GlContext, GlFlavor};
use thrust_raster::backend::{BufferKind, BufferUse};

const BLOCKS: [&str; 5] = ["Frame", "Surface", "Lamps", "Kinds", "Globes"];
const SAMPLERS: [&str; 19] = [
    "albedoMap",
    "armMap",
    "normalMap",
    "skyMap",
    "shadowMap",
    "cellMap",
    "instanceMap",
    "boneMap",
    "morphMap",
    "sourceMap",
    "shelterMap",
    "probeMap",
    "mirrorMap",
    "lampShadowMap",
    "farShadeMap",
    "plainShadowMap",
    "depthMap",
    "occlusionMap",
    "artMap",
];
const WEB: bool = cfg!(target_family = "wasm");
const TIMERS: usize = if WEB { 8 } else { 4 };
const WHOLE_NUMBERS: [u32; 2] = [3, 4];
const UNMASKED_RENDERER: u32 = 0x9246;
const TIMER_EXTENSIONS: [&str; 2] = ["GL_EXT_disjoint_timer_query", "EXT_disjoint_timer_query_webgl2"];
const SHOWN_MESSAGES: u32 = 20;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Block {
    Frame,
    Surface,
    Lamps,
    Kinds,
    Globes,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unit {
    Albedo,
    Arm,
    Normal,
    Sky,
    Shadow,
    Cells,
    Instances,
    Bones,
    Morphs,
    Source,
    Shelter,
    Probe,
    Mirror,
    LampShadow,
    FarShade,
    PlainShadow,
    Depth,
    Occlusion,
    Art,
}

pub struct Buffer {
    raw: glow::Buffer,
    target: u32,
    size: usize,
}

pub(crate) struct Target {
    pub framebuffer: glow::Framebuffer,
    pub renderbuffers: Vec<glow::Renderbuffer>,
    pub bytes: usize,
}

#[derive(Clone, Copy)]
pub(crate) struct Capabilities {
    pub embedded: bool,
    pub coding: TextureCoding,
    bc: bool,
    etc2: bool,
    pub anisotropy: f32,
    pub largest_texture: u32,
    pub uniform_alignment: usize,
    pub samples: u32,
    timers: bool,
    pub starts_later: bool,
    tile_samples: Option<tiles::Storage>,
    invalidate: bool,
    parallel_compile: bool,
    mesa: bool,
}

pub(crate) struct Attribute {
    pub slot: u32,
    pub count: i32,
    pub format: Format,
    pub stride: i32,
    pub offset: usize,
    pub per_instance: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Format {
    Float,
    SignedUnit16,
    Unit16,
    Integer16,
    Integer32,
}

pub(crate) struct Device {
    gl: glow::Context,
    context: GlContext,
    layout: glow::VertexArray,
    pub can: Capabilities,
    messages: Arc<AtomicU32>,
    queries: Vec<glow::Query>,
    asked: Cell<usize>,
    answered: Cell<usize>,
}

impl Buffer {
    pub fn size(&self) -> usize {
        self.size
    }
}

fn number(value: usize) -> Result<i32> {
    i32::try_from(value).map_err(Error::wrap("gl.limit", "size"))
}

fn functions(context: &GlContext) -> glow::Context {
    #[cfg(target_family = "wasm")]
    return glow::Context::from_webgl2_context(context.raw());
    #[cfg(not(target_family = "wasm"))]
    unsafe {
        glow::Context::from_loader_function_cstr(|name| context.function(name))
    }
}

fn new_layout(gl: &glow::Context) -> Result<glow::VertexArray> {
    unsafe { gl.create_vertex_array() }.map_err(Error::wrap("gl.memory", "vertex array"))
}

fn below(what: &str) -> Error {
    Error::new("gl.limit", format!("the device is too old: {what}"))
}

impl Device {
    pub fn new(context: GlContext) -> Result<Self> {
        context.make_current()?;
        let mut gl = functions(&context);
        let embedded = context.flavor() == GlFlavor::Embedded;
        let version = gl.version();
        let version = (version.major, version.minor);
        if version < if embedded { (3, 0) } else { (3, 3) } {
            return Err(below(&format!("version {}.{}", version.0, version.1)));
        }
        let has = |name: &str| gl.supported_extensions().contains(name);
        let rgtc = !embedded || has("GL_EXT_texture_compression_rgtc") || has("EXT_texture_compression_rgtc");
        let s3tc = has("WEBGL_compressed_texture_s3tc") && has("WEBGL_compressed_texture_s3tc_srgb")
            || has("GL_EXT_texture_compression_s3tc")
                && (has("GL_EXT_texture_sRGB") || has("GL_EXT_texture_compression_s3tc_srgb"));
        let anisotropic = has("GL_EXT_texture_filter_anisotropic")
            || has("EXT_texture_filter_anisotropic")
            || !embedded && version >= (4, 6);
        let etc2 = embedded && !WEB
            || has("WEBGL_compressed_texture_etc")
            || version >= (4, 3)
            || has("GL_ARB_ES3_compatibility");
        let get = |name| unsafe { gl.get_parameter_i32(name) };
        let can = Capabilities {
            embedded,
            coding: match (rgtc && s3tc, etc2) {
                (true, _) => TextureCoding::Bc,
                (false, true) => TextureCoding::Etc2,
                (false, false) => TextureCoding::Plain,
            },
            bc: rgtc && s3tc,
            etc2,
            anisotropy: if anisotropic {
                unsafe { gl.get_parameter_f32(glow::MAX_TEXTURE_MAX_ANISOTROPY_EXT) }
            } else {
                1.0
            },
            largest_texture: get(glow::MAX_TEXTURE_SIZE) as u32,
            uniform_alignment: get(glow::UNIFORM_BUFFER_OFFSET_ALIGNMENT).max(16) as usize,
            samples: get(glow::MAX_SAMPLES).max(1) as u32,
            starts_later: WEB,
            timers: !embedded || TIMER_EXTENSIONS.into_iter().any(&has),
            tile_samples: (embedded && has(tiles::EXTENSION))
                .then(|| tiles::storage(context.function(c"glRenderbufferStorageMultisampleEXT")))
                .flatten(),
            parallel_compile: has("GL_KHR_parallel_shader_compile") || has("GL_ARB_parallel_shader_compile"),
            mesa: unsafe { gl.get_parameter_string(glow::VERSION) }.contains("Mesa"),
            invalidate: embedded || version >= (4, 3) || has("GL_ARB_invalidate_subdata"),
        };
        if get(glow::MAX_VERTEX_TEXTURE_IMAGE_UNITS) < 3 {
            return Err(below("textures in vertex shaders"));
        }
        let messages = Arc::new(AtomicU32::new(0));
        if gl.supports_debug() {
            let count = messages.clone();
            unsafe {
                gl.enable(glow::DEBUG_OUTPUT);
                gl.enable(glow::DEBUG_OUTPUT_SYNCHRONOUS);
                gl.debug_message_callback(move |_, kind, id, _, text| {
                    let bad = matches!(
                        kind,
                        glow::DEBUG_TYPE_ERROR
                            | glow::DEBUG_TYPE_UNDEFINED_BEHAVIOR
                            | glow::DEBUG_TYPE_DEPRECATED_BEHAVIOR
                            | glow::DEBUG_TYPE_PORTABILITY
                    );
                    if bad && count.fetch_add(1, Ordering::Relaxed) < SHOWN_MESSAGES {
                        eprintln!("OpenGL {id}: {text}");
                    }
                });
            }
        }
        let mut queries = Vec::new();
        let layout = new_layout(&gl)?;
        unsafe {
            gl.bind_vertex_array(Some(layout));
            for slot in WHOLE_NUMBERS {
                gl.vertex_attrib_4_u32(slot, 0, 0, 0, 0);
            }
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
            if !can.embedded {
                gl.enable(glow::TEXTURE_CUBE_MAP_SEAMLESS);
            }
            if can.timers {
                for _ in 0..TIMERS {
                    queries.push(gl.create_query().map_err(Error::wrap("gl.memory", "timer"))?);
                }
            }
        }
        Ok(Self {
            gl,
            context,
            layout,
            can,
            messages,
            queries,
            asked: Cell::new(0),
            answered: Cell::new(0),
        })
    }

    pub fn beside(&self) -> Result<Self> {
        let gl = functions(&self.context);
        Ok(Self {
            layout: new_layout(&gl)?,
            gl,
            context: self.context.clone(),
            can: self.can,
            messages: self.messages.clone(),
            queries: Vec::new(),
            asked: Cell::new(0),
            answered: Cell::new(0),
        })
    }

    pub fn take_over(&self) {
        unsafe { self.gl.bind_vertex_array(Some(self.layout)) };
    }

    pub fn choose_coding(&mut self, coding: Option<TextureCoding>) -> Result<()> {
        let Some(coding) = coding else {
            return Ok(());
        };
        let known = match coding {
            TextureCoding::Bc => self.can.bc,
            TextureCoding::Etc2 => self.can.etc2,
            TextureCoding::Plain => true,
        };
        if !known {
            return Err(below(&format!("no {coding:?} textures")));
        }
        self.can.coding = coding;
        Ok(())
    }

    pub fn has_timers(&self) -> bool {
        self.can.timers
    }

    pub fn has_window(&self) -> bool {
        self.context.has_window()
    }

    pub fn make_current(&self) -> Result<()> {
        self.context.make_current()
    }

    pub fn present(&mut self, size: [u32; 2]) -> Result<()> {
        self.context.present(size)
    }

    pub fn describe(&self) -> String {
        unsafe {
            let named = WEB
                && self
                    .gl
                    .supported_extensions()
                    .contains("WEBGL_debug_renderer_info");
            let name = self
                .gl
                .get_parameter_string(if named { UNMASKED_RENDERER } else { glow::RENDERER });
            format!("{name}, {}", self.gl.get_parameter_string(glow::VERSION))
        }
    }

    pub fn problems(&self) -> u32 {
        for _ in 0..16 {
            let error = unsafe { self.gl.get_error() };
            if error == glow::NO_ERROR {
                break;
            }
            if self.messages.fetch_add(1, Ordering::Relaxed) < SHOWN_MESSAGES {
                eprintln!("OpenGL error {error:#x}");
            }
        }
        self.messages.load(Ordering::Relaxed)
    }

    pub fn check(&self, what: &str) -> Result<()> {
        match unsafe { self.gl.get_error() } {
            glow::NO_ERROR => Ok(()),
            glow::OUT_OF_MEMORY => Err(Error::new("gl.memory", format!("{what}: out of memory"))),
            error => Err(Error::new("gl.call", format!("{what}: error {error:#x}"))),
        }
    }

    pub fn wait_idle(&self) {
        unsafe { self.gl.finish() };
    }

    pub fn set_cascade(&self, program: &Program, cascade: i32) {
        unsafe {
            self.gl
                .uniform_1_i32(self.places(program).cascade.as_ref(), cascade)
        };
    }

    pub fn set_morphs(&self, program: &Program, [x, y, z, w]: [i32; 4]) {
        unsafe {
            self.gl
                .uniform_4_i32(self.places(program).morphs.as_ref(), x, y, z, w)
        };
    }

    pub fn set_board(&self, program: &Program, place: Mat4) {
        let values = place.to_cols_array();
        unsafe {
            self.gl
                .uniform_matrix_4_f32_slice(self.places(program).board.as_ref(), false, &values);
        }
    }

    pub fn set_lens(&self, program: &Program, lens: Mat4) {
        let values = lens.to_cols_array();
        unsafe {
            self.gl
                .uniform_matrix_4_f32_slice(self.places(program).lens.as_ref(), false, &values);
        }
    }

    pub fn set_paint(&self, program: &Program, [x, y, z]: [[f32; 4]; 3], opacity: f32) {
        let rows = [x, y, z, [opacity, 0.0, 0.0, 0.0]];
        unsafe {
            self.gl
                .uniform_4_f32_slice(self.places(program).paint.as_ref(), rows.as_flattened());
        }
    }

    pub fn set_texel(&self, program: &Program, [x, y, z]: [f32; 3]) {
        unsafe {
            self.gl
                .uniform_3_f32(self.places(program).texel.as_ref(), x, y, z)
        };
    }

    pub fn buffer(&self, kind: BufferKind, size: usize, usage: BufferUse) -> Result<Buffer> {
        let target = match kind {
            BufferKind::Vertices => glow::ARRAY_BUFFER,
            BufferKind::Indices => glow::ELEMENT_ARRAY_BUFFER,
            BufferKind::Uniforms => glow::UNIFORM_BUFFER,
        };
        let usage = match usage {
            BufferUse::Fixed => glow::STATIC_DRAW,
            BufferUse::Patched | BufferUse::PerFrame => glow::DYNAMIC_DRAW,
        };
        let size = size.max(16);
        let raw = unsafe {
            let raw = self
                .gl
                .create_buffer()
                .map_err(Error::wrap("gl.memory", "buffer"))?;
            self.gl.bind_buffer(target, Some(raw));
            self.gl.buffer_data_size(target, number(size)?, usage);
            raw
        };
        self.check("buffer")?;
        Ok(Buffer { raw, target, size })
    }

    pub fn write_buffer(&self, buffer: &Buffer, offset: usize, bytes: &[u8]) -> Result<()> {
        if offset + bytes.len() > buffer.size {
            return Err(Error::new("gl.memory", "a write ends behind its buffer"));
        }
        unsafe {
            self.gl.bind_buffer(buffer.target, Some(buffer.raw));
            self.gl
                .buffer_sub_data_u8_slice(buffer.target, number(offset)?, bytes);
        }
        Ok(())
    }

    pub fn bind_block(&self, block: Block, buffer: &Buffer, offset: usize, size: usize) {
        let (offset, size) = (offset as i32, size as i32);
        unsafe {
            self.gl
                .bind_buffer_range(glow::UNIFORM_BUFFER, block as u32, Some(buffer.raw), offset, size);
        }
    }

    pub fn delete_buffer(&self, buffer: Buffer) {
        unsafe { self.gl.delete_buffer(buffer.raw) };
    }
}
