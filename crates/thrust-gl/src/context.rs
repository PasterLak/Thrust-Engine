use crate::target::Target;
use glow::HasContext;
use glutin::config::{ConfigTemplateBuilder, GlConfig as _};
use glutin::context::{
    ContextApi, ContextAttributesBuilder, GlProfile, NotCurrentGlContext, PossiblyCurrentContext, Version,
};
use glutin::display::{Display, DisplayApiPreference, GlDisplay};
use glutin::surface::{GlSurface, Surface, SurfaceAttributesBuilder, SwapInterval, WindowSurface};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawWindowHandle};
use std::any::Any;
use std::num::NonZeroU32;
use thrust_core::{Error, Result};

pub struct GlConfig {
    pub vsync: bool,
}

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
    context: PossiblyCurrentContext,
    surface: Surface<WindowSurface>,
    _display: Display,
    _window: Box<dyn Any>,
    screen: [u32; 2],
    empty: glow::VertexArray,
    renderer: String,
}

fn failed<E: std::fmt::Display>(step: &'static str) -> impl FnOnce(E) -> Error {
    Error::wrap("gl.context", step)
}

pub(crate) fn missing(what: &'static str) -> impl FnOnce(String) -> Error {
    Error::wrap("gl.create", what)
}

fn preference(window: RawWindowHandle) -> DisplayApiPreference {
    #[cfg(windows)]
    return DisplayApiPreference::Wgl(Some(window));
    #[cfg(not(windows))]
    {
        let _ = window;
        DisplayApiPreference::Egl
    }
}

fn sides(size: [u32; 2]) -> [NonZeroU32; 2] {
    size.map(|side| NonZeroU32::new(side).unwrap_or(NonZeroU32::MIN))
}

impl Gl {
    pub fn new<W>(window: &W, size: [u32; 2], config: &GlConfig) -> Result<Self>
    where
        W: HasWindowHandle + HasDisplayHandle + Clone + 'static,
    {
        let raw_window = window.window_handle().map_err(failed("window handle"))?.as_raw();
        let raw_display = window
            .display_handle()
            .map_err(failed("display handle"))?
            .as_raw();
        let display =
            unsafe { Display::new(raw_display, preference(raw_window)) }.map_err(failed("open display"))?;
        let template = ConfigTemplateBuilder::new()
            .with_depth_size(0)
            .with_stencil_size(0)
            .compatible_with_native_window(raw_window)
            .build();
        let choice = unsafe { display.find_configs(template) }
            .map_err(failed("list pixel formats"))?
            .min_by_key(|config| (config.num_samples(), config.depth_size(), config.alpha_size()))
            .ok_or_else(|| Error::new("gl.context", "no pixel format fits the window"))?;
        let attributes = ContextAttributesBuilder::new()
            .with_context_api(ContextApi::OpenGl(Some(Version::new(3, 3))))
            .with_profile(GlProfile::Core)
            .build(Some(raw_window));
        let context =
            unsafe { display.create_context(&choice, &attributes) }.map_err(failed("create OpenGL 3.3"))?;
        let [width, height] = sides(size);
        let attributes = SurfaceAttributesBuilder::<WindowSurface>::new().build(raw_window, width, height);
        let surface = unsafe { display.create_window_surface(&choice, &attributes) }
            .map_err(failed("create surface"))?;
        let context = context.make_current(&surface).map_err(failed("activate"))?;
        let interval = if config.vsync {
            SwapInterval::Wait(NonZeroU32::MIN)
        } else {
            SwapInterval::DontWait
        };
        if let Err(error) = surface.set_swap_interval(&context, interval) {
            eprintln!("[gl] swap interval: {error}");
        }
        let raw =
            unsafe { glow::Context::from_loader_function_cstr(|symbol| display.get_proc_address(symbol)) };
        let renderer = unsafe { raw.get_parameter_string(glow::RENDERER) };
        let empty = unsafe { raw.create_vertex_array() }.map_err(missing("vertex array"))?;
        unsafe { raw.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1) };
        Ok(Self {
            raw,
            context,
            surface,
            _display: display,
            _window: Box::new(window.clone()),
            screen: size,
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
        if size != self.screen {
            let [width, height] = sides(size);
            self.surface.resize(&self.context, width, height);
            self.screen = size;
        }
    }

    pub fn present(&self) -> Result<()> {
        self.surface
            .swap_buffers(&self.context)
            .map_err(Error::wrap("gl.present", "swap buffers"))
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
