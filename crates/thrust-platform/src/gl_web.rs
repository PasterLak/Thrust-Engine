use crate::{Window, web};
use js_sys::{Object, Reflect};
use std::ffi::{CStr, c_void};
use thrust_core::{Error, Result};
use wasm_bindgen::JsCast;
use web_sys::{HtmlCanvasElement, WebGl2RenderingContext};
use winit::platform::web::WindowExtWebSys;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GlFlavor {
    Desktop,
    Embedded,
}

#[derive(Clone, Copy, Debug)]
pub struct GlConfig {
    pub flavor: GlFlavor,
    pub debug: bool,
    pub vertical_sync: bool,
}

#[derive(Clone)]
pub struct GlContext {
    raw: WebGl2RenderingContext,
    canvas: HtmlCanvasElement,
    size: [u32; 2],
    shown: bool,
}

fn failed(text: &str) -> Error {
    Error::new("gl.context", text)
}

pub enum GlHelper {}

impl GlHelper {
    pub fn begin(self) -> Result<GlContext> {
        match self {}
    }
}

impl GlContext {
    pub fn for_window(window: &Window, _: GlConfig) -> Result<Self> {
        let canvas = window.raw().canvas().ok_or_else(|| failed("no canvas"))?;
        let wishes = Object::new();
        for (name, value) in [
            ("alpha", false.into()),
            ("antialias", false.into()),
            ("depth", false.into()),
            ("stencil", false.into()),
            ("powerPreference", "high-performance".into()),
        ] {
            let _ = Reflect::set(&wishes, &name.into(), &value);
        }
        let raw = canvas
            .get_context_with_context_options("webgl2", &wishes)
            .ok()
            .flatten()
            .ok_or_else(|| failed("this browser has no WebGL 2"))?;
        let mut context = Self {
            raw: raw.unchecked_into(),
            canvas,
            size: [0; 2],
            shown: false,
        };
        context.fit(window.size());
        Ok(context)
    }

    fn fit(&mut self, size: [u32; 2]) {
        if size != self.size {
            self.canvas.set_width(size[0]);
            self.canvas.set_height(size[1]);
            self.size = size;
        }
    }

    pub fn raw(&self) -> WebGl2RenderingContext {
        self.raw.clone()
    }

    pub fn function(&self, _: &CStr) -> *const c_void {
        std::ptr::null()
    }

    pub fn flavor(&self) -> GlFlavor {
        GlFlavor::Embedded
    }

    pub fn has_window(&self) -> bool {
        true
    }

    pub fn helper(&self) -> Result<Option<GlHelper>> {
        Ok(None)
    }

    pub fn make_current(&self) -> Result<()> {
        Ok(())
    }

    pub fn present(&mut self, size: [u32; 2]) -> Result<()> {
        if self.raw.is_context_lost() {
            return Err(failed(
                "the browser took the graphics context away, load the page again",
            ));
        }
        self.fit(size);
        if !std::mem::replace(&mut self.shown, true) {
            web::tell_state("shown", "");
        }
        Ok(())
    }
}
