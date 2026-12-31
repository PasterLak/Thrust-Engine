use crate::calls::{Call, Calls};
use crate::canvas::WebGpuCanvas;
use crate::context::{WebGpuContext, limits};
use crate::drawing::Open;
use crate::extras::{Extras, Nothing, Samplers};
use crate::looks::{Finishing, Looks};
use crate::pipelines::{Drawn, Pipelines};
use crate::raw::{Group, Recorder};
use crate::targets::{Shadows, Targets};
use crate::timer::Timer;
pub use crate::transfer::{Buffer, Texture};
use crate::transfer::{Device, Gone};
use std::rc::Rc;
use thrust_core::math::Mat4;
use thrust_core::{Error, Result};
use thrust_platform::WebGpuSurface;
use thrust_raster::backend::{
    Backend, Batch, BufferKind, BufferUse, Frame, Limits, Look, Paint, Part, ShownSplats, Step, Target,
    TextureLayout,
};
use thrust_raster::{Quad, Quality, RendererConfig};
use wasm_bindgen::JsValue;

const TRAIL_CORNERS: u32 = 14;
const MANY: u32 = 4;

pub struct WebGpu {
    pub(crate) device: Device,
    pub(crate) surface: WebGpuSurface,
    pub(crate) quality: Quality,
    pub(crate) pipelines: Pipelines,
    pub(crate) samplers: Samplers,
    pub(crate) nothing: Nothing,
    pub(crate) targets: Targets,
    pub(crate) shadows: Shadows,
    pub(crate) extras: Extras,
    pub(crate) overlay: Option<Texture>,
    pub(crate) calls: Calls,
    pub(crate) call: Call,
    pub(crate) call_due: bool,
    pub(crate) shared: [Option<Rc<Group>>; 2],
    pub(crate) recorder: Option<Recorder>,
    pub(crate) open: Option<Open>,
    pub(crate) shown: Option<JsValue>,
    pub(crate) timer: Option<Timer>,
    pub(crate) target: Target,
    pub(crate) area: [u32; 2],
    pub(crate) window: Option<[i32; 4]>,
    pub(crate) hidden: bool,
    pub(crate) lens: Mat4,
    pub(crate) looks: Option<Looks>,
    pub(crate) finishing: Finishing,
    pub(crate) opened: bool,
    limits: Limits,
}

fn possible(quality: &Quality) -> Quality {
    Quality {
        samples: if quality.samples > 1 { MANY } else { 1 },
        ..*quality
    }
}

fn cascades(device: &Device, quality: &Quality) -> Shadows {
    Shadows::new(device, quality, quality.shadow_side, quality.shadow_cascades)
}

impl Backend for WebGpu {
    type Context = WebGpuContext;
    type Buffer = Buffer;
    type Texture = Texture;
    type Canvas = WebGpuCanvas;
    const FILMS_FROM_TOP: bool = true;

    fn new(context: WebGpuContext, config: &RendererConfig) -> Result<Self> {
        let WebGpuContext { gpu, mut surface } = context;
        let limits = limits(&gpu, config.coding)?;
        let quality = possible(&config.quality.checked(limits.samples, limits.largest_texture));
        let device = Device::new(&gpu);
        let (samplers, nothing) = (Samplers::new(&device, &quality), Nothing::new(&device));
        surface.fit(config.output);
        Ok(Self {
            pipelines: Pipelines::new(&gpu, &surface.text("format")),
            targets: Targets::new(&device, config.output, &quality),
            shadows: cascades(&device, &quality),
            extras: Extras::new(&device, &quality, &nothing, &samplers),
            calls: Calls::new(&gpu, &device.groups),
            timer: Timer::new(&gpu),
            call: Call::new(),
            call_due: true,
            shared: [None, None],
            overlay: None,
            recorder: None,
            open: None,
            shown: None,
            target: Target::Scene,
            area: [1; 2],
            window: None,
            hidden: false,
            lens: Mat4::IDENTITY,
            looks: None,
            finishing: Finishing::default(),
            opened: false,
            device,
            surface,
            quality,
            samplers,
            nothing,
            limits,
        })
    }

    fn limits(&self) -> Limits {
        self.limits
    }

    fn change_quality(&mut self, quality: &Quality) -> Result<()> {
        let quality = possible(quality);
        self.drop_looks();
        let device = &self.device;
        self.samplers = Samplers::new(device, &quality);
        let extras = Extras::new(device, &quality, &self.nothing, &self.samplers);
        std::mem::replace(&mut self.extras, extras).delete(device);
        std::mem::replace(&mut self.shadows, cascades(device, &quality)).delete(device);
        let targets = Targets::new(device, self.targets.output, &quality);
        std::mem::replace(&mut self.targets, targets).delete(device);
        self.pipelines.forget();
        self.quality = quality;
        Ok(())
    }

    fn resize(&mut self, output: [u32; 2], quality: &Quality) -> Result<()> {
        self.quality = possible(quality);
        let targets = Targets::new(&self.device, output, &self.quality);
        std::mem::replace(&mut self.targets, targets).delete(&self.device);
        self.drop_looks();
        self.surface.fit(output);
        Ok(())
    }

    fn output(&self) -> [u32; 2] {
        self.targets.output
    }

    fn inner(&self) -> [u32; 2] {
        self.targets.inner
    }

    fn target_bytes(&self) -> usize {
        self.targets.bytes()
            + self.shadows.bytes
            + self.extras.bytes()
            + self.calls.bytes()
            + self.looks.as_ref().map_or(0, |looks| looks.bytes)
    }

    fn buffer(&self, kind: BufferKind, size: usize, _: BufferUse) -> Result<Buffer> {
        Ok(self.device.buffer(kind, size))
    }

    fn write_buffer(&self, buffer: &Buffer, offset: usize, bytes: &[u8]) -> Result<()> {
        self.device.write_buffer(buffer, offset, bytes)
    }

    fn delete_buffer(&self, buffer: Buffer) {
        self.device.drop_later(Gone::Buffer(buffer.raw));
    }

    fn buffer_bytes(buffer: &Buffer) -> usize {
        buffer.size
    }

    fn texture(&self, layout: TextureLayout) -> Result<Texture> {
        self.device.texture(&layout)
    }

    fn write_texture(&self, texture: &Texture, level: u32, place: [usize; 4], bytes: &[u8]) -> Result<()> {
        self.device.write_texture(texture, level, place, bytes)
    }

    fn delete_texture(&self, texture: Texture) {
        self.device.drop_later(Gone::Texture(texture.raw));
    }

    fn texture_bytes(texture: &Texture) -> usize {
        texture.bytes
    }

    fn make_current(&self) -> Result<()> {
        Ok(())
    }

    fn check(&self, _: &str) -> Result<()> {
        Ok(())
    }

    fn begin_frame(&mut self) -> Result<()> {
        self.submit();
        self.shown = None;
        Ok(())
    }

    fn begin_drawing(&mut self, frame: &Frame<Self>) {
        self.finishing = Finishing {
            blurs: frame.blurs(),
            grades: frame.grades(),
        };
    }

    fn begin_target(&mut self, frame: &Frame<Self>, target: Target) -> Result<()> {
        if target == Target::Film {
            self.targets
                .prepare_film(&self.device, frame.size(), &self.quality);
        }
        if target == Target::Scene && (frame.occludes() || frame.blurs()) {
            self.prepare_looks();
        }
        self.opened = false;
        let plan = self.scene_plan(frame).filter(|_| target == Target::Scene);
        let (usual, area) = self.plan_of(target);
        let plan = plan.unwrap_or_else(|| usual.clone());
        self.area = area;
        self.target = target;
        self.window = frame.window().filter(|_| target == Target::Mirror);
        self.open_pass(frame, target, &plan);
        Ok(())
    }

    fn set_step(&mut self, step: Step) {
        self.aim_step(step);
    }

    fn set_look(&mut self, step: Step, look: Look) {
        self.choose_look(step, look);
    }

    fn set_material(&mut self, frame: &Frame<Self>, _: Step, material: u32) {
        self.bind_material(frame, material);
    }

    fn draw_batch(&mut self, frame: &Frame<Self>, _: Step, batch: &Batch) {
        self.put_batch(frame, batch);
    }

    fn draw_sky(&mut self) {
        self.put_screen(Drawn::Sky);
    }

    fn draw_particles(&mut self, specks: &Buffer, kinds: &Buffer, count: u32) {
        self.throw(Drawn::Speck, specks, kinds, [4, count]);
    }

    fn draw_trails(&mut self, specks: &Buffer, kinds: &Buffer, count: u32) {
        self.throw(Drawn::Trail, specks, kinds, [TRAIL_CORNERS, count]);
    }

    fn cast_particles(&mut self, _: usize, specks: &Buffer, kinds: &Buffer, count: u32) {
        self.throw(Drawn::SpeckShadow, specks, kinds, [4, count]);
    }

    fn mirror_size(&self) -> [u32; 2] {
        let mirror = self.targets.mirror.as_ref();
        mirror.map_or(self.targets.inner, |room| room.picture.size)
    }

    fn set_lens(&mut self, lens: Mat4) {
        self.lens = lens;
    }

    fn set_paint(&mut self, frame: &Frame<Self>, paint: &Paint) {
        self.start_paint(frame, paint);
    }

    fn draw_painted(&mut self, frame: &Frame<Self>, part: &Part, instance: u32) {
        self.draw_part(frame, part, instance, 1);
    }

    fn draw_board(&mut self, picture: &Texture, place: Mat4, opacity: f32) {
        self.put_board(picture, place, opacity);
    }

    fn keep_film(&mut self, picture: &Texture, size: [u32; 2]) {
        self.copy_film(picture, size);
    }

    fn draw_splats(&mut self, splats: &ShownSplats<Self>) {
        self.put_splats(splats);
    }

    fn show_overlay(&mut self, picture: Option<([u32; 2], &[u8])>) -> Result<()> {
        self.keep_overlay(picture)
    }

    fn occlude(&mut self, frame: &Frame<Self>) {
        self.find_contacts(frame);
    }

    fn end_target(&mut self) {
        self.close();
        if let Target::Probe(face) = self.target {
            self.keep_face(face);
        }
    }

    fn end_drawing(&mut self) -> Result<()> {
        Ok(())
    }

    fn canvas(&self, letters: usize, quads: usize) -> Result<WebGpuCanvas> {
        let format = self.surface.text("format");
        WebGpuCanvas::on(&self.device.gpu, None, &format, letters, quads)
    }

    fn paint_over(&mut self, canvas: &mut WebGpuCanvas, quads: &[Quad]) -> Result<()> {
        self.lay_canvas(canvas, quads)
    }

    fn gpu_milliseconds(&self) -> Option<f32> {
        self.timer.as_ref().and_then(|timer| timer.milliseconds.get())
    }

    fn present(&mut self) -> Result<()> {
        self.finish();
        self.submit();
        if self.shown.take().is_some() {
            self.surface.tell_shown();
        }
        Ok(())
    }

    fn read_picture(&self) -> Result<Vec<u8>> {
        Err(Error::new(
            "webgpu.picture",
            "a browser gives pictures back only later",
        ))
    }

    fn wait_idle(&self) -> Result<()> {
        Ok(())
    }

    fn describe(&self) -> String {
        format!("{}, WebGPU", self.surface.text("name"))
    }

    fn problems(&self) -> u32 {
        self.surface.problems()
    }
}
