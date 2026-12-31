use crate::context::{WebGpuContext, screen_view};
use crate::groups::{Kind, Part};
use crate::pipelines::{Drawn, Pipelines};
use crate::raw::{Gpu, list, object};
use crate::targets::{color, plan};
use crate::transfer::{Buffer, Device, Gone, Texture};
use thrust_core::bytemuck::{bytes_of, cast_slice};
use thrust_core::{Error, Result};
use thrust_platform::WebGpuSurface;
use thrust_raster::backend::{BufferKind, Filter, Pixels, TextureLayout};
use thrust_raster::{Canvas, Quad, Quality};
use wasm_bindgen::JsValue;

const SCREEN_BYTES: usize = 16;

pub struct WebGpuCanvas {
    device: Device,
    surface: Option<WebGpuSurface>,
    pipelines: Pipelines,
    quality: Quality,
    screen: Buffer,
    quads: Buffer,
    letters: Texture,
    pictures: Texture,
    smooth: JsValue,
}

fn no_picture() -> Error {
    Error::new("webgpu.picture", "a browser gives pictures back only later")
}

impl WebGpuCanvas {
    pub(crate) fn on(
        gpu: &Gpu,
        surface: Option<WebGpuSurface>,
        format: &str,
        letters: usize,
        quads: usize,
    ) -> Result<Self> {
        let device = Device::new(gpu);
        let plain = |pixels, side: usize| TextureLayout::plain(pixels, [side as u32; 2], Filter::Exact, None);
        let smooth = object([("minFilter", "linear".into()), ("magFilter", "linear".into())]);
        Ok(Self {
            surface,
            pipelines: Pipelines::new(gpu, format),
            quality: Quality::phone(),
            screen: device.buffer(BufferKind::Uniforms, SCREEN_BYTES),
            quads: device.buffer(BufferKind::Vertices, quads * size_of::<Quad>()),
            letters: device.texture(&plain(Pixels::Coverage, letters))?,
            pictures: device.texture(&plain(Pixels::Rgba8, 1))?,
            smooth: gpu.create_sampler(&smooth),
            device,
        })
    }

    pub(crate) fn draw(&mut self, view: &JsValue, load: &str, size: [u32; 2], quads: &[Quad]) -> Result<()> {
        let device = &self.device;
        let [width, height] = size.map(|side| 1.0 / side.max(1) as f32);
        device.write_buffer(&self.screen, 0, bytes_of(&[width, height, 0.0, 0.0]))?;
        device.write_buffer(&self.quads, 0, cast_slice(quads))?;
        let recorder = device.gpu.create_command_encoder();
        let pass = recorder.begin_render_pass(&plan(Some(color(view, load)), None));
        if !quads.is_empty() {
            let parts = [
                (0, self.screen.part(SCREEN_BYTES)),
                (1, self.letters.part()),
                (2, self.pictures.part()),
                (3, Part::Sampler(&self.smooth)),
            ];
            let group = device.groups.find(Kind::Paint, &parts);
            pass.set_pipeline(self.pipelines.of(&device.groups, &self.quality, Drawn::Quads));
            pass.set_group(0, &group);
            pass.set_vertices(0, &self.quads.raw, 0.0);
            pass.draw(4, quads.len() as u32);
        }
        pass.end();
        device.gpu.queue().submit(&list([recorder.finish()]));
        device.bury();
        Ok(())
    }
}

impl Canvas for WebGpuCanvas {
    type Context = WebGpuContext;

    fn new(context: WebGpuContext, letters: usize, quads: usize) -> Result<Self> {
        let format = context.surface.text("format");
        Self::on(&context.gpu, Some(context.surface), &format, letters, quads)
    }

    fn write_letters(&self, place: [usize; 4], pixels: &[u8]) -> Result<()> {
        self.device.write_texture(&self.letters, 0, place, pixels)
    }

    fn open_pictures(&mut self, side: usize) -> Result<()> {
        let layout = TextureLayout::plain(Pixels::Rgba8, [side as u32; 2], Filter::Smooth, None);
        let made = self.device.texture(&layout)?;
        let old = std::mem::replace(&mut self.pictures, made);
        self.device.drop_later(Gone::Texture(old.raw));
        Ok(())
    }

    fn write_picture(&self, place: [usize; 4], pixels: &[u8]) -> Result<()> {
        self.device.write_texture(&self.pictures, 0, place, pixels)
    }

    fn present(&mut self, size: [u32; 2], quads: &[Quad]) -> Result<()> {
        let Some(surface) = &mut self.surface else {
            return Ok(());
        };
        surface.fit(size);
        let view = screen_view(surface);
        surface.tell_shown();
        self.draw(&view, "clear", size, quads)
    }

    fn picture(&mut self, _: [u32; 2], _: &[Quad]) -> Result<Vec<u8>> {
        Err(no_picture())
    }

    fn describe(&self) -> String {
        let name = self.surface.as_ref().map(|surface| surface.text("name"));
        format!("{}, WebGPU", name.unwrap_or_default())
    }

    fn problems(&self) -> u32 {
        self.surface.as_ref().map_or(0, WebGpuSurface::problems)
    }
}
