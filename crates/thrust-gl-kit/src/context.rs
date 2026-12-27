use crate::target::Target;
use glow::HasContext;
use std::ffi::{CStr, c_void};
use thrust_core::{Error, Result};
use thrust_platform::{GlContext, GlFlavor};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Blend {
    Off,
    Add,
    Premultiplied,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Depth {
    Off,
    Test,
    Write,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Raster {
    pub blend: Blend,
    pub depth: Depth,
    pub cull: bool,
    pub mirrored: bool,
}

impl Raster {
    pub const SOLID: Self = Self {
        blend: Blend::Off,
        depth: Depth::Write,
        cull: true,
        mirrored: false,
    };
    pub const SCREEN: Self = Self {
        blend: Blend::Off,
        depth: Depth::Off,
        cull: false,
        mirrored: false,
    };
}

pub struct Gl {
    pub(crate) raw: glow::Context,
    context: Option<GlContext>,
    screen: [u32; 2],
    empty: glow::VertexArray,
    renderer: String,
}

pub(crate) fn missing(what: &'static str) -> impl FnOnce(String) -> Error {
    Error::wrap("gl.create", what)
}

impl Gl {
    pub fn new(context: GlContext, screen: [u32; 2]) -> Result<Self> {
        if !context.has_window() || context.flavor() != GlFlavor::Desktop {
            return Err(Error::new(
                "gl.context",
                "the kit needs desktop OpenGL in a window",
            ));
        }
        context.make_current()?;
        let raw = unsafe { glow::Context::from_loader_function_cstr(|name| context.function(name)) };
        unsafe { raw.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1) };
        Self::with(raw, Some(context), screen)
    }

    #[allow(clippy::missing_safety_doc)]
    pub unsafe fn guest(load: impl FnMut(&CStr) -> *const c_void, screen: [u32; 2]) -> Result<Self> {
        let raw = unsafe { glow::Context::from_loader_function_cstr(load) };
        let version = raw.version();
        if version.is_embedded || (version.major, version.minor) < (3, 3) {
            return Err(Error::new("gl.context", "the host needs desktop OpenGL 3.3"));
        }
        Self::with(raw, None, screen)
    }

    fn with(raw: glow::Context, context: Option<GlContext>, screen: [u32; 2]) -> Result<Self> {
        let renderer = unsafe { raw.get_parameter_string(glow::RENDERER) };
        let empty = unsafe { raw.create_vertex_array() }.map_err(missing("vertex array"))?;
        Ok(Self {
            raw,
            context,
            screen,
            empty,
            renderer,
        })
    }

    pub fn renderer(&self) -> &str {
        &self.renderer
    }

    pub fn screen(&self) -> [u32; 2] {
        self.screen
    }

    pub fn resize(&mut self, size: [u32; 2]) {
        self.screen = size;
    }

    pub fn present(&mut self) -> Result<()> {
        match &mut self.context {
            Some(context) => context.present(self.screen),
            None => Err(Error::new("gl.context", "the host shows the picture")),
        }
    }

    pub fn begin(&self, target: Option<&Target>, clear: Option<[f32; 4]>) {
        let size = target.map_or(self.screen, Target::size);
        unsafe {
            self.raw
                .bind_framebuffer(glow::FRAMEBUFFER, target.map(|target| target.framebuffer));
            self.raw.viewport(0, 0, size[0] as i32, size[1] as i32);
            if let Some([red, green, blue, alpha]) = clear {
                self.raw.depth_mask(true);
                self.raw.clear_color(red, green, blue, alpha);
                self.raw.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
            }
        }
    }

    pub(crate) fn set_raster(&self, raster: Raster) {
        let switch = |state: u32, on: bool| unsafe {
            if on {
                self.raw.enable(state);
            } else {
                self.raw.disable(state);
            }
        };
        switch(glow::BLEND, raster.blend != Blend::Off);
        switch(glow::DEPTH_TEST, raster.depth != Depth::Off);
        switch(glow::CULL_FACE, raster.cull);
        switch(glow::CLIP_DISTANCE0, raster.mirrored);
        unsafe {
            self.raw
                .front_face(if raster.mirrored { glow::CW } else { glow::CCW });
            self.raw.depth_func(glow::LEQUAL);
            self.raw.depth_mask(raster.depth == Depth::Write);
            match raster.blend {
                Blend::Off => {}
                Blend::Add => self.raw.blend_func(glow::ONE, glow::ONE),
                Blend::Premultiplied => self.raw.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA),
            }
        }
    }

    pub fn draw_screen(&self) {
        unsafe {
            self.raw.bind_vertex_array(Some(self.empty));
            self.raw.draw_arrays(glow::TRIANGLES, 0, 3);
        }
    }

    pub fn read_screen(&self) -> Vec<u8> {
        let [width, height] = self.screen;
        let row = width as usize * 4;
        let mut pixels = vec![0; row * height as usize];
        unsafe {
            self.raw.bind_framebuffer(glow::FRAMEBUFFER, None);
            self.raw.read_pixels(
                0,
                0,
                width as i32,
                height as i32,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::Slice(Some(&mut pixels)),
            );
        }
        pixels.chunks_exact(row).rev().flatten().copied().collect()
    }

    pub fn check(&self) -> Result<()> {
        match unsafe { self.raw.get_error() } {
            glow::NO_ERROR => Ok(()),
            code => Err(Error::new("gl.error", format!("OpenGL error {code:#x}"))),
        }
    }
}
