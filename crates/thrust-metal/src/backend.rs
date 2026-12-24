#![allow(unsafe_code)]

use crate::context::{Gpu, MetalContext};
use crate::formats::{format, pack_color, row_bytes, stored_bytes};
use crate::pass::{Encoder, Pass, Slot, Unit, fragment_bytes, fragment_texture, screen, vertex_bytes};
use crate::pipelines::{Pipelines, Shaders};
use crate::recorder::{RawBuffer, Recorder, fill, memory, shared_buffer};
use crate::targets::{PassPlan, RawTexture, Shadows, Targets};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::ProtocolObject;
use objc2_metal::{
    MTLBlitCommandEncoder, MTLBuffer, MTLCommandBuffer, MTLCommandEncoder, MTLDevice, MTLDrawable,
    MTLGPUFamily, MTLOrigin, MTLRenderCommandEncoder, MTLResourceOptions, MTLSize, MTLStorageMode,
    MTLTextureDescriptor, MTLTextureUsage,
};
use objc2_quartz_core::CAMetalDrawable;
use std::cell::RefCell;
use std::ptr::NonNull;
use thrust_asset::TextureCoding;
use thrust_core::{Error, Result, bytemuck};
use thrust_platform::MetalSurface;
use thrust_raster::backend::{Backend, BufferKind, BufferUse, Frame, Limits, Pixels, TextureLayout};
use thrust_raster::{Quality, RendererConfig};

const SHADOW_SLOPE: f32 = 1.6;
const SHADOW_UNITS: f32 = 2.0;
const SHARPENING: f32 = 0.35;
const LARGEST_TEXTURE: u32 = 16_384;
const UNIFORM_ALIGNMENT: usize = 256;

pub struct Buffer {
    pub(crate) raw: RawBuffer,
    size: usize,
    direct: bool,
}

pub struct Texture {
    pub(crate) raw: RawTexture,
    pixels: Pixels,
    size: [u32; 2],
    bytes: usize,
}

pub struct Metal {
    gpu: Gpu,
    surface: Option<MetalSurface>,
    limits: Limits,
    recorder: RefCell<Recorder>,
    shaders: Shaders,
    pipelines: Pipelines,
    targets: Targets,
    shadows: Shadows,
    drawable: Option<Retained<ProtocolObject<dyn CAMetalDrawable>>>,
}

fn size(width: usize, height: usize) -> MTLSize {
    MTLSize {
        width,
        height,
        depth: 1,
    }
}

fn origin(x: usize, y: usize) -> MTLOrigin {
    MTLOrigin { x, y, z: 0 }
}

fn limits(gpu: &Gpu, wanted: Option<TextureCoding>) -> Result<Limits> {
    let blocks = gpu.supportsBCTextureCompression();
    let mobile = gpu.supportsFamily(MTLGPUFamily::Apple2);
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
        return Err(Error::new("metal.limit", text));
    }
    let samples = [8, 4, 2]
        .into_iter()
        .find(|count| gpu.supportsTextureSampleCount(*count));
    Ok(Limits {
        coding,
        largest_texture: LARGEST_TEXTURE,
        uniform_alignment: UNIFORM_ALIGNMENT,
        samples: samples.unwrap_or(1) as u32,
    })
}

fn possible(gpu: &Gpu, quality: &Quality) -> Quality {
    let mut samples = quality.samples.max(1);
    while samples > 1 && !gpu.supportsTextureSampleCount(samples as usize) {
        samples -= 1;
    }
    Quality { samples, ..*quality }
}

impl Metal {
    fn encoder(&self, plan: &PassPlan) -> Result<Encoder> {
        let mut recorder = self.recorder.borrow_mut();
        recorder.end_copies();
        recorder
            .commands()?
            .renderCommandEncoderWithDescriptor(plan)
            .ok_or_else(|| Error::new("metal.memory", "no render encoder"))
    }

    fn draw_shadows(&self, frame: &Frame<Self>) -> Result<()> {
        for (layer, plan) in self.shadows.layers.iter().enumerate() {
            let encoder = self.encoder(plan)?;
            if layer < frame.lit_cascades() {
                encoder.setDepthStencilState(Some(&self.shaders.shadow_depth));
                encoder.setDepthBias_slopeScale_clamp(SHADOW_UNITS, SHADOW_SLOPE, 0.0);
                vertex_bytes(&encoder, Slot::Cascade, &(layer as u32));
                let pass = Pass {
                    encoder: &encoder,
                    frame,
                    pipelines: &self.pipelines,
                    shadow: true,
                };
                pass.bind();
                pass.draw(layer + 1, false);
            }
            encoder.endEncoding();
        }
        Ok(())
    }

    fn draw_scene(&self, frame: &Frame<Self>) -> Result<()> {
        let encoder = self.encoder(&self.targets.scene)?;
        let pass = Pass {
            encoder: &encoder,
            frame,
            pipelines: &self.pipelines,
            shadow: false,
        };
        pass.bind();
        fragment_texture(&encoder, Unit::Shadow, &self.shadows.map);
        encoder.setDepthStencilState(Some(&self.shaders.solid_depth));
        pass.draw(0, false);
        encoder.setDepthStencilState(Some(&self.shaders.behind_depth));
        screen(&encoder, &self.pipelines.sky);
        pass.draw(0, true);
        encoder.endEncoding();
        Ok(())
    }

    fn finish(&mut self) -> Result<()> {
        if let Some(surface) = &self.surface {
            self.drawable = surface.layer().nextDrawable();
        }
        let color = unsafe { self.targets.copy.colorAttachments().objectAtIndexedSubscript(0) };
        match (&self.drawable, &self.targets.screen) {
            (Some(drawable), _) => color.setTexture(Some(&drawable.texture())),
            (None, Some(_)) => {}
            (None, None) => return Ok(()),
        }
        let encoder = self.encoder(&self.targets.copy)?;
        let [width, height] = self.targets.inner.map(|side| 1.0 / side as f32);
        let scaled = self.targets.inner != self.targets.output;
        let sharpening = if scaled { SHARPENING } else { 0.0 };
        fragment_bytes(&encoder, Slot::Texel, &[width, height, sharpening, 0.0]);
        fragment_texture(&encoder, Unit::Source, &self.targets.picture);
        screen(&encoder, &self.pipelines.copy);
        encoder.endEncoding();
        if self.drawable.is_some() {
            color.setTexture(None);
        }
        Ok(())
    }

    fn settle(&self) {
        let mut recorder = self.recorder.borrow_mut();
        recorder.submit(false);
        recorder.finish(0);
    }

    fn upload(
        &self,
        texture: &Texture,
        layer: usize,
        level: u32,
        place: [usize; 4],
        bytes: &[u8],
    ) -> Result<()> {
        let [x, y, width, height] = place;
        let stored = stored_bytes(texture.pixels, bytes.len());
        let mut recorder = self.recorder.borrow_mut();
        let (staging, offset) = recorder.stage(stored)?;
        if texture.pixels == Pixels::Sky {
            let start = unsafe { staging.contents().cast::<u8>().add(offset).cast::<u32>() };
            for (index, color) in bytemuck::cast_slice::<u8, [f32; 3]>(bytes).iter().enumerate() {
                unsafe { start.add(index).write(pack_color(*color)) };
            }
        } else {
            fill(&staging, offset, bytes)?;
        }
        let row = row_bytes(texture.pixels, width as u32);
        unsafe {
            recorder
                .copies()?
                .copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                    &staging,
                    offset,
                    row,
                    stored,
                    size(width, height),
                    &texture.raw,
                    layer,
                    level as usize,
                    origin(x, y),
                );
        }
        Ok(())
    }
}

impl Backend for Metal {
    type Context = MetalContext;
    type Buffer = Buffer;
    type Texture = Texture;

    fn new(context: MetalContext, config: &RendererConfig) -> Result<Self> {
        autoreleasepool(|_| {
            let MetalContext { gpu, surface } = context;
            let limits = limits(&gpu, config.coding)?;
            let quality = config.quality.checked(limits.samples, limits.largest_texture);
            let quality = possible(&gpu, &quality);
            let shaders = Shaders::new(&gpu)?;
            Ok(Self {
                recorder: RefCell::new(Recorder::new(&gpu)?),
                pipelines: Pipelines::new(&gpu, &shaders, &quality, surface.is_some())?,
                targets: Targets::new(&gpu, config.output, &quality, surface.is_some())?,
                shadows: Shadows::new(&gpu, &quality)?,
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
            let pipelines = Pipelines::new(gpu, &self.shaders, &quality, windowed)?;
            let targets = Targets::new(gpu, self.targets.output, &quality, windowed)?;
            self.shadows = Shadows::new(gpu, &quality)?;
            self.pipelines = pipelines;
            self.targets = targets;
            Ok(())
        })
    }

    fn resize(&mut self, output: [u32; 2], quality: &Quality) -> Result<()> {
        autoreleasepool(|_| {
            let quality = possible(&self.gpu, quality);
            self.targets = Targets::new(&self.gpu, output, &quality, self.surface.is_some())?;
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
        self.targets.bytes + self.shadows.bytes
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
        autoreleasepool(|_| {
            let descriptor = MTLTextureDescriptor::new();
            descriptor.setPixelFormat(format(layout.pixels));
            unsafe {
                descriptor.setWidth(layout.size[0] as usize);
                descriptor.setHeight(layout.size[1] as usize);
                descriptor.setMipmapLevelCount(layout.levels as usize);
            }
            descriptor.setUsage(MTLTextureUsage::ShaderRead);
            descriptor.setStorageMode(MTLStorageMode::Private);
            let raw = self.gpu.newTextureWithDescriptor(&descriptor);
            let bytes = layout.bytes();
            let texture = Texture {
                raw: raw.ok_or_else(|| memory("a texture"))?,
                pixels: layout.pixels,
                size: layout.size,
                bytes: stored_bytes(layout.pixels, bytes),
            };
            if let Some(data) = layout.data {
                for level in 0..layout.levels {
                    let start = layout.pixels.bytes_before(layout.size, level);
                    let length = layout.pixels.level_bytes(layout.size, level);
                    let part = data
                        .get(start..start + length)
                        .ok_or_else(|| Error::new("metal.memory", "a texture is shorter than its size"))?;
                    let [width, height] = layout.size.map(|side| (side >> level).max(1) as usize);
                    self.upload(&texture, 0, level, [0, 0, width, height], part)?;
                }
            }
            Ok(texture)
        })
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

    fn draw(&mut self, frame: &Frame<Self>) -> Result<()> {
        autoreleasepool(|_| {
            self.draw_shadows(frame)?;
            self.draw_scene(frame)?;
            if self.surface.is_none() {
                self.finish()?;
                self.recorder.get_mut().submit(true);
            }
            Ok(())
        })
    }

    fn gpu_milliseconds(&self) -> Option<f32> {
        self.recorder.borrow().milliseconds
    }

    fn present(&mut self) -> Result<()> {
        if self.surface.is_none() {
            return Ok(());
        }
        autoreleasepool(|_| {
            self.finish()?;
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
        autoreleasepool(|_| {
            let [width, height] = self.targets.output.map(|side| side as usize);
            let bytes = width * height * 4;
            let buffer = self
                .gpu
                .newBufferWithLength_options(bytes, MTLResourceOptions::StorageModeShared)
                .ok_or_else(|| memory("a picture"))?;
            unsafe {
                self.recorder
                    .borrow_mut()
                    .copies()?
                    .copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage(
                        self.targets.finished(),
                        0,
                        0,
                        origin(0, 0),
                        size(width, height),
                        &buffer,
                        0,
                        width * 4,
                        bytes,
                    );
            }
            self.check("read picture")?;
            let start: NonNull<u8> = buffer.contents().cast();
            let mut pixels = unsafe { std::slice::from_raw_parts(start.as_ptr(), bytes) }.to_vec();
            for alpha in pixels.iter_mut().skip(3).step_by(4) {
                *alpha = 255;
            }
            Ok(pixels)
        })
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
