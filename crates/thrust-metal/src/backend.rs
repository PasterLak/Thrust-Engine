#![allow(unsafe_code)]

use crate::canvas::MetalCanvas;
use crate::context::{Gpu, MetalContext, limits};
use crate::extras::Extras;
use crate::looks::{Finishing, Looks};
use crate::pass::{
    Encoder, Slot, Unit, bind_frame, bind_material, draw_batch, fragment_bytes, fragment_texture, screen,
    throw_specks,
};
use crate::pipelines::{Pipeline, Pipelines, Shaders};
use crate::recorder::{RawBuffer, Recorder, fill, memory, shared_buffer};
use crate::soil::Laying;
use crate::targets::{PassPlan, RawTexture, Shadows, Targets};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::ProtocolObject;
use objc2_metal::{
    MTLBlitCommandEncoder, MTLCommandBuffer, MTLCommandEncoder, MTLDevice, MTLDrawable,
    MTLRenderCommandEncoder, MTLResourceOptions,
};
use objc2_quartz_core::CAMetalDrawable;
use std::cell::RefCell;
use thrust_asset::TextureCoding;
use thrust_core::math::Mat4;
use thrust_core::{Error, Result};
use thrust_platform::MetalSurface;
use thrust_raster::backend::{
    Backend, Batch, BufferKind, BufferUse, Frame, Limits, Look, Paint, Part, Pixels, ShownSplats, Step,
    Target, TextureLayout,
};
use thrust_raster::{Quad, Quality, RendererConfig, SurfaceShader};

const SHADOW_SLOPE: f32 = 1.6;
const SHADOW_UNITS: f32 = 2.0;
const SHARPENING: f32 = 0.35;
const TRAIL_CORNERS: usize = 14;

pub struct Buffer {
    pub(crate) raw: RawBuffer,
    size: usize,
    direct: bool,
}

pub struct Texture {
    pub(crate) raw: RawTexture,
    pub(crate) pixels: Pixels,
    pub(crate) size: [u32; 2],
    pub(crate) bytes: usize,
}

pub struct Metal {
    pub(crate) gpu: Gpu,
    pub(crate) surface: Option<MetalSurface>,
    limits: Limits,
    pub(crate) recorder: RefCell<Recorder>,
    pub(crate) shaders: Shaders,
    pub(crate) pipelines: Pipelines,
    pub(crate) targets: Targets,
    pub(crate) looks: Option<Looks>,
    pub(crate) finishing: Finishing,
    pub(crate) uniforms: Option<RawBuffer>,
    pub(crate) quality: Quality,
    pub(crate) shadows: Shadows,
    pub(crate) extras: Extras,
    pub(crate) overlay: Option<Texture>,
    pub(crate) open: Option<Encoder>,
    pub(crate) lens: Mat4,
    pub(crate) laying: Laying,
    pub(crate) area: [u32; 2],
    pub(crate) window: Option<[i32; 4]>,
    pub(crate) hidden: bool,
    pub(crate) pass: Target,
    failure: Option<Error>,
    pub(crate) drawable: Option<Retained<ProtocolObject<dyn CAMetalDrawable>>>,
}

fn possible(gpu: &Gpu, quality: &Quality) -> Quality {
    let mut samples = quality.samples.max(1);
    while samples > 1 && !gpu.supportsTextureSampleCount(samples as usize) {
        samples -= 1;
    }
    Quality { samples, ..*quality }
}

impl Metal {
    pub(crate) fn encoder(&self, plan: &PassPlan) -> Result<Encoder> {
        let mut recorder = self.recorder.borrow_mut();
        recorder.end_copies();
        recorder
            .commands()?
            .renderCommandEncoderWithDescriptor(plan)
            .ok_or_else(|| Error::new("metal.memory", "no render encoder"))
    }

    pub(crate) fn open_pass(&self, frame: &Frame<Self>, target: Target, plan: &PassPlan) -> Result<Encoder> {
        let encoder = self.encoder(plan)?;
        bind_frame(&encoder, frame, &self.pipelines.sampler);
        if !matches!(target, Target::Shadow(_) | Target::LampShadow(_)) {
            fragment_texture(&encoder, Unit::Shadow, &self.shadows.map);
            self.extras.bind(&encoder, target, self.targets.mirror_picture());
        }
        Ok(encoder)
    }

    pub(crate) fn finish(&mut self) -> Result<()> {
        if let Some(error) = self.failure.take() {
            return Err(error);
        }
        let (_, changed) = self.finish_pipeline();
        let scaled = self.targets.inner != self.targets.output;
        self.targets.on_screen = self.surface.is_none() && (changed || scaled);
        if self.targets.on_screen {
            self.targets.prepare_screen(&self.gpu)?;
        }
        if let Some(surface) = &self.surface {
            self.drawable = surface.layer().nextDrawable();
        }
        let color = unsafe { self.targets.copy.colorAttachments().objectAtIndexedSubscript(0) };
        match &self.drawable {
            Some(drawable) => color.setTexture(Some(&drawable.texture())),
            None if self.targets.on_screen => {}
            None => return self.cover_picture(),
        }
        let encoder = self.encoder(&self.targets.copy)?;
        let [width, height] = self.targets.inner.map(|side| 1.0 / side as f32);
        let sharpening = if self.targets.inner[1] < self.targets.output[1] {
            SHARPENING
        } else {
            0.0
        };
        fragment_bytes(
            &encoder,
            Slot::Texel,
            &[width, height, sharpening, self.targets.output[1] as f32],
        );
        fragment_texture(&encoder, Unit::Source, &self.targets.picture);
        self.bind_finish(&encoder);
        screen(&encoder, self.finish_pipeline().0);
        self.cover(&encoder);
        encoder.endEncoding();
        if self.drawable.is_some() {
            color.setTexture(None);
        }
        Ok(())
    }

    fn throw(&self, pipeline: &Pipeline, pool: [&Buffer; 2], sizes: [usize; 2]) {
        if let Some(encoder) = self.open.as_ref().filter(|_| !self.hidden) {
            throw_specks(encoder, pipeline, pool, sizes);
        }
    }

    fn settle(&self) {
        let mut recorder = self.recorder.borrow_mut();
        recorder.submit(false);
        recorder.finish(0);
    }
}

impl Backend for Metal {
    type Context = MetalContext;
    type Buffer = Buffer;
    type Texture = Texture;
    type Canvas = MetalCanvas;
    const FILMS_FROM_TOP: bool = true;

    fn new(context: MetalContext, config: &RendererConfig) -> Result<Self> {
        autoreleasepool(|_| {
            let MetalContext { gpu, surface } = context;
            let limits = limits(&gpu, config.coding)?;
            let quality = config.quality.checked(limits.samples, limits.largest_texture);
            let quality = possible(&gpu, &quality);
            let shaders = Shaders::new(&gpu, &quality)?;
            Ok(Self {
                recorder: RefCell::new(Recorder::new(&gpu)?),
                pipelines: Pipelines::new(&gpu, &shaders, &quality, surface.is_some())?,
                targets: Targets::new(&gpu, config.output, &quality, surface.is_some())?,
                shadows: Shadows::new(&gpu, &quality)?,
                extras: Extras::new(&gpu, &quality)?,
                overlay: None,
                open: None,
                lens: Mat4::IDENTITY,
                laying: Laying::default(),
                area: [1; 2],
                window: None,
                hidden: false,
                pass: Target::Scene,
                failure: None,
                looks: None,
                finishing: Finishing::default(),
                uniforms: None,
                quality,
                drawable: None,
                shaders,
                limits,
                surface,
                gpu,
            })
        })
    }

    fn limits(&self) -> Limits {
        self.limits
    }

    fn change_quality(&mut self, quality: &Quality) -> Result<()> {
        autoreleasepool(|_| {
            self.settle();
            let (gpu, windowed) = (&self.gpu, self.surface.is_some());
            let quality = possible(gpu, quality);
            let shaders = self.shaders.changed(gpu, &quality)?;
            let pipelines =
                Pipelines::new(gpu, shaders.as_ref().unwrap_or(&self.shaders), &quality, windowed)?;
            let targets = Targets::new(gpu, self.targets.output, &quality, windowed)?;
            let extras = Extras::new(gpu, &quality)?;
            self.shadows = Shadows::new(gpu, &quality)?;
            self.extras = extras;
            self.pipelines = pipelines;
            self.targets = targets;
            self.looks = None;
            self.quality = quality;
            if let Some(shaders) = shaders {
                self.shaders = shaders;
            }
            Ok(())
        })
    }

    fn resize(&mut self, output: [u32; 2], quality: &Quality) -> Result<()> {
        autoreleasepool(|_| {
            let quality = possible(&self.gpu, quality);
            self.targets = Targets::new(&self.gpu, output, &quality, self.surface.is_some())?;
            self.looks = None;
            self.quality = quality;
            if let Some(surface) = &self.surface {
                surface.fit(output);
            }
            Ok(())
        })
    }

    fn output(&self) -> [u32; 2] {
        self.targets.output
    }

    fn inner(&self) -> [u32; 2] {
        self.targets.inner
    }

    fn target_bytes(&self) -> usize {
        let looks = self.looks.as_ref().map_or(0, |looks| looks.bytes);
        self.targets.bytes + self.shadows.bytes + self.extras.bytes + looks
    }

    fn buffer(&self, _: BufferKind, size: usize, usage: BufferUse) -> Result<Buffer> {
        let size = size.max(16);
        let direct = usage == BufferUse::PerFrame;
        let raw = if direct {
            shared_buffer(&self.gpu, size)?
        } else {
            self.gpu
                .newBufferWithLength_options(size, MTLResourceOptions::StorageModePrivate)
                .ok_or_else(|| memory("a buffer"))?
        };
        Ok(Buffer { raw, size, direct })
    }

    fn write_buffer(&self, buffer: &Buffer, offset: usize, bytes: &[u8]) -> Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        if buffer.direct {
            return fill(&buffer.raw, offset, bytes);
        }
        if offset + bytes.len() > buffer.size || !offset.is_multiple_of(4) || !bytes.len().is_multiple_of(4) {
            return Err(Error::new("metal.memory", "a write does not fit its buffer"));
        }
        autoreleasepool(|_| {
            let mut recorder = self.recorder.borrow_mut();
            let (staging, start) = recorder.stage(bytes.len())?;
            fill(&staging, start, bytes)?;
            unsafe {
                recorder
                    .copies()?
                    .copyFromBuffer_sourceOffset_toBuffer_destinationOffset_size(
                        &staging,
                        start,
                        &buffer.raw,
                        offset,
                        bytes.len(),
                    );
            }
            Ok(())
        })
    }

    fn delete_buffer(&self, _: Buffer) {}

    fn buffer_bytes(buffer: &Buffer) -> usize {
        buffer.size
    }

    fn texture(&self, layout: TextureLayout) -> Result<Texture> {
        autoreleasepool(|_| self.make_texture(&layout))
    }

    fn write_texture(&self, texture: &Texture, level: u32, place: [usize; 4], bytes: &[u8]) -> Result<()> {
        let [x, y, width, height] = place;
        let most = texture.size.map(|side| (side >> level).max(1) as usize);
        let wanted = texture.pixels.level_bytes([width as u32, height as u32], 0);
        let plain = !matches!(
            texture.pixels,
            Pixels::Material(TextureCoding::Bc | TextureCoding::Etc2, _)
        );
        if x + width > most[0] || y + height > most[1] || bytes.len() != wanted || !plain {
            return Err(Error::new("metal.memory", "a write does not fit its texture"));
        }
        autoreleasepool(|_| self.upload(texture, 0, level, place, bytes))
    }

    fn delete_texture(&self, _: Texture) {}

    fn texture_bytes(texture: &Texture) -> usize {
        texture.bytes
    }

    fn make_current(&self) -> Result<()> {
        Ok(())
    }

    fn check(&self, what: &str) -> Result<()> {
        autoreleasepool(|_| {
            let before = self.recorder.borrow().problems;
            self.settle();
            if self.recorder.borrow().problems > before {
                return Err(Error::new(
                    "metal.call",
                    format!("{what}: the GPU reported an error"),
                ));
            }
            Ok(())
        })
    }

    fn begin_frame(&mut self) -> Result<()> {
        self.drawable = None;
        autoreleasepool(|_| self.recorder.get_mut().begin_frame());
        Ok(())
    }

    fn begin_drawing(&mut self, frame: &Frame<Self>) {
        self.uniforms = Some(frame.frame().raw.clone());
        self.finishing = Finishing {
            blurs: frame.blurs(),
            grades: frame.grades(),
        };
    }

    fn begin_target(&mut self, frame: &Frame<Self>, target: Target) -> Result<()> {
        autoreleasepool(|_| {
            if target == Target::Scene && (frame.occludes() || frame.blurs()) {
                self.prepare_looks()?;
            }
            if target == Target::Film {
                self.targets
                    .prepare_film(&self.gpu, frame.size(), &self.quality)?;
            }
            let (plan, area) = self.plan_of(target);
            let plan = if target == Target::Scene {
                self.scene_plan(frame)
            } else {
                plan
            };
            let encoder = self.open_pass(frame, target, plan)?;
            self.area = area;
            self.laying.scene_lens = frame.matrix();
            self.pass = target;
            self.window = frame.window().filter(|_| target == Target::Mirror);
            self.open = Some(encoder);
            Ok(())
        })
    }

    fn set_step(&mut self, step: Step) {
        self.cut(self.window);
        let Some(encoder) = &self.open else { return };
        let state = match step {
            Step::Shadow(_) | Step::LampShadow(_) => &self.shaders.shadow_depth,
            Step::Early | Step::Solid => &self.shaders.solid_depth,
            _ => &self.shaders.behind_depth,
        };
        encoder.setDepthStencilState(Some(state));
        if step.casts() {
            encoder.setDepthBias_slopeScale_clamp(SHADOW_UNITS, SHADOW_SLOPE, 0.0);
            self.aim_lens(encoder, step);
        }
    }

    fn set_look(&mut self, step: Step, look: Look) {
        if let Some(encoder) = &self.open {
            encoder.setRenderPipelineState(self.pipelines.of(
                step,
                look,
                matches!(self.pass, Target::Probe(_)),
            ));
        }
    }

    fn set_material(&mut self, frame: &Frame<Self>, step: Step, material: u32) {
        if let Some(encoder) = &self.open {
            bind_material(encoder, frame, step, material);
        }
    }

    fn draw_batch(&mut self, frame: &Frame<Self>, _: Step, batch: &Batch) {
        if let Some(encoder) = self.open.as_ref().filter(|_| !self.hidden) {
            draw_batch(encoder, frame, batch);
        }
    }

    fn draw_sky(&mut self) {
        if let Some(encoder) = self.open.as_ref().filter(|_| !self.hidden) {
            screen(encoder, &self.pipelines.sky);
        }
    }

    fn draw_particles(&mut self, specks: &Buffer, kinds: &Buffer, count: u32) {
        self.throw(&self.pipelines.speck, [specks, kinds], [4, count as usize]);
    }

    fn draw_trails(&mut self, specks: &Buffer, kinds: &Buffer, count: u32) {
        self.throw(
            &self.pipelines.trail,
            [specks, kinds],
            [TRAIL_CORNERS, count as usize],
        );
    }

    fn cast_particles(&mut self, _: usize, specks: &Buffer, kinds: &Buffer, count: u32) {
        self.throw(&self.pipelines.speck_shadow, [specks, kinds], [4, count as usize]);
    }

    fn mirror_size(&self) -> [u32; 2] {
        self.targets.mirror_size()
    }

    fn set_lens(&mut self, lens: Mat4) {
        self.lens = lens;
    }

    fn set_paint(&mut self, frame: &Frame<Self>, paint: &Paint) {
        self.start_paint(frame, paint);
    }

    fn draw_painted(&mut self, frame: &Frame<Self>, part: &Part, instance: u32) {
        self.paint_part(frame, part, instance);
    }

    fn has_ground(&self) -> bool {
        true
    }

    fn begin_ground(&mut self, indices: &Buffer, lens: Mat4) {
        self.start_ground(indices, lens);
    }

    fn begin_ground_cast(&mut self, indices: &Buffer, lens: Mat4) {
        self.start_ground_cast(indices, lens);
    }

    fn begin_far_shade(&mut self) -> Result<()> {
        autoreleasepool(|_| self.open_far_shade())
    }

    fn occlude(&mut self, frame: &Frame<Self>) {
        self.failure = autoreleasepool(|_| self.find_contacts(frame)).err();
    }

    fn keep_film(&mut self, picture: &Texture, size: [u32; 2]) {
        autoreleasepool(|_| self.copy_film(picture, size));
    }

    fn draw_splats(&mut self, splats: &ShownSplats<Self>) {
        self.put_splats(splats);
    }

    fn add_surface_shader(&mut self, shader: &SurfaceShader) -> Result<()> {
        autoreleasepool(|_| {
            let pipelines = self.shaders.dress(&self.gpu, &self.quality, shader)?;
            self.pipelines.own.push(pipelines);
            Ok(())
        })
    }

    fn draw_patch(&mut self, vertices: &Buffer, start: usize, rows: [[f32; 4]; 3], count: u32) {
        self.put_patch(vertices, start, rows, count);
    }

    fn forget_depth(&mut self) {
        self.empty_depth();
    }

    fn draw_board(&mut self, picture: &Texture, place: Mat4, opacity: f32) {
        self.put_board(picture, place, opacity);
    }

    fn show_overlay(&mut self, picture: Option<([u32; 2], &[u8])>) -> Result<()> {
        self.keep_overlay(picture)
    }

    fn end_target(&mut self) {
        if let Some(encoder) = self.open.take() {
            encoder.endEncoding();
        }
        if let Target::Probe(face) = self.pass {
            autoreleasepool(|_| self.keep_face(face));
        }
    }

    fn end_drawing(&mut self) -> Result<()> {
        if self.surface.is_some() {
            return Ok(());
        }
        autoreleasepool(|_| {
            self.finish()?;
            self.recorder.get_mut().submit(true);
            Ok(())
        })
    }

    fn canvas(&self, letters: usize, quads: usize) -> Result<MetalCanvas> {
        self.make_canvas(letters, quads)
    }

    fn paint_over(&mut self, canvas: &mut MetalCanvas, quads: &[Quad]) -> Result<()> {
        autoreleasepool(|_| self.lay_canvas(canvas, quads))
    }

    fn gpu_milliseconds(&self) -> Option<f32> {
        self.recorder.borrow().milliseconds
    }

    fn present(&mut self) -> Result<()> {
        if self.surface.is_none() {
            return Ok(());
        }
        autoreleasepool(|_| {
            if self.drawable.is_none() {
                self.finish()?;
            }
            let recorder = self.recorder.get_mut();
            if let Some(drawable) = self.drawable.take() {
                let drawable: &ProtocolObject<dyn MTLDrawable> = ProtocolObject::from_ref(&*drawable);
                recorder.commands()?.presentDrawable(drawable);
            }
            recorder.submit(true);
            Ok(())
        })
    }

    fn read_picture(&self) -> Result<Vec<u8>> {
        if self.surface.is_some() && self.targets.inner != self.targets.output {
            return Err(Error::new(
                "metal.picture",
                "a scaled picture is only kept without a window",
            ));
        }
        autoreleasepool(|_| self.copy_out())
    }

    fn wait_idle(&self) -> Result<()> {
        autoreleasepool(|_| self.settle());
        Ok(())
    }

    fn describe(&self) -> String {
        format!("{}, Metal", self.gpu.name())
    }

    fn problems(&self) -> u32 {
        self.recorder.borrow().problems
    }
}
