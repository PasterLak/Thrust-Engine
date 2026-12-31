use crate::{Window, web};
use js_sys::Reflect;
use thrust_core::{Error, Result};
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::HtmlCanvasElement;
use winit::platform::web::WindowExtWebSys;

const FOUND: &str = "thrustGpu";

#[wasm_bindgen]
pub fn wants_webgpu() {}

pub struct WebGpuSurface {
    found: JsValue,
    device: JsValue,
    context: JsValue,
    canvas: HtmlCanvasElement,
    size: [u32; 2],
    shown: bool,
}

fn failed(text: &str) -> Error {
    Error::new("webgpu.context", text)
}

fn field(object: &JsValue, name: &str) -> Option<JsValue> {
    let value = Reflect::get(object, &name.into()).ok()?;
    (!value.is_undefined() && !value.is_null()).then_some(value)
}

impl WebGpuSurface {
    pub fn is_there() -> bool {
        field(&js_sys::global(), FOUND).is_some()
    }

    pub fn for_window(window: &Window) -> Result<Self> {
        let none = || failed("this browser has no WebGPU");
        let found = field(&js_sys::global(), FOUND).ok_or_else(none)?;
        let device = field(&found, "device").ok_or_else(none)?;
        let canvas = window.raw().canvas().ok_or_else(|| failed("no canvas"))?;
        let context = canvas.get_context("webgpu").ok().flatten().ok_or_else(none)?;
        let mut surface = Self {
            found,
            device,
            context: context.unchecked_into(),
            canvas,
            size: [0; 2],
            shown: false,
        };
        surface.fit(window.size());
        Ok(surface)
    }

    pub fn device(&self) -> &JsValue {
        &self.device
    }

    pub fn context(&self) -> &JsValue {
        &self.context
    }

    pub fn text(&self, name: &str) -> String {
        field(&self.found, name)
            .and_then(|value| value.as_string())
            .unwrap_or_default()
    }

    pub fn problems(&self) -> u32 {
        field(&self.found, "problems")
            .and_then(|value| value.as_f64())
            .unwrap_or(0.0) as u32
    }

    pub fn fit(&mut self, size: [u32; 2]) {
        if size != self.size {
            self.canvas.set_width(size[0]);
            self.canvas.set_height(size[1]);
            self.size = size;
        }
    }

    pub fn tell_shown(&mut self) {
        if !std::mem::replace(&mut self.shown, true) {
            web::tell_state("shown", "");
        }
    }
}
