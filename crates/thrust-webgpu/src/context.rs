use crate::raw::{Gpu, Screen, object};
use thrust_asset::TextureCoding;
use thrust_core::{Error, Result};
use thrust_platform::{WebGpuSurface, Window};
use thrust_raster::backend::Limits;
use wasm_bindgen::{JsCast, JsValue};

const LARGEST_TEXTURE: u32 = 8192;

pub struct WebGpuContext {
    pub(crate) gpu: Gpu,
    pub(crate) surface: WebGpuSurface,
}

impl WebGpuContext {
    pub fn is_there() -> bool {
        WebGpuSurface::is_there()
    }

    pub fn for_window(window: &Window) -> Result<Self> {
        let surface = WebGpuSurface::for_window(window)?;
        let gpu: Gpu = surface.device().clone().unchecked_into();
        let screen: &Screen = surface.context().unchecked_ref();
        screen.configure(&object([
            ("device", gpu.clone().into()),
            ("format", surface.text("format").into()),
            ("alphaMode", "opaque".into()),
        ]));
        Ok(Self { gpu, surface })
    }
}

pub(crate) fn screen_view(surface: &WebGpuSurface) -> JsValue {
    let screen: &Screen = surface.context().unchecked_ref();
    screen.current().view(&object([]))
}

pub(crate) fn limits(gpu: &Gpu, wanted: Option<TextureCoding>) -> Result<Limits> {
    let has = |name: &str| gpu.features().has(&name.into());
    let (blocks, mobile) = (has("texture-compression-bc"), has("texture-compression-etc2"));
    let coding = wanted.unwrap_or(match (blocks, mobile) {
        (true, _) => TextureCoding::Bc,
        (false, true) => TextureCoding::Etc2,
        (false, false) => TextureCoding::Plain,
    });
    let known = match coding {
        TextureCoding::Bc => blocks,
        TextureCoding::Etc2 => mobile,
        TextureCoding::Plain => true,
    };
    if !known {
        let text = format!("this GPU has no {coding:?} textures");
        return Err(Error::new("webgpu.limit", text));
    }
    Ok(Limits {
        coding,
        largest_texture: LARGEST_TEXTURE,
        uniform_alignment: 256,
        samples: 4,
        hides_covered: false,
        exact_timer: true,
        studio: true,
        shelter: true,
        effects: true,
        films: true,
        particles: true,
    })
}
