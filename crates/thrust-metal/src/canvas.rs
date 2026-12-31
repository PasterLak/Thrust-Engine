#![allow(unsafe_code)]

use crate::MetalContext;
use crate::context::{Gpu, SCREEN};
use crate::pass::Encoder;
use crate::pipelines::{Pipeline, failed};
use crate::recorder::{RawBuffer, Recorder, fill, memory, shared_buffer};
use crate::targets::RawTexture;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBlendFactor, MTLBlitCommandEncoder, MTLBuffer, MTLClearColor, MTLCommandBuffer, MTLCommandEncoder,
    MTLDevice, MTLDrawable, MTLLibrary, MTLLoadAction, MTLOrigin, MTLPixelFormat, MTLPrimitiveType,
    MTLRenderCommandEncoder, MTLRenderPassDescriptor, MTLRenderPipelineDescriptor, MTLResourceOptions,
    MTLSize, MTLStorageMode, MTLStoreAction, MTLTexture, MTLTextureDescriptor, MTLTextureUsage,
};
use objc2_quartz_core::CAMetalDrawable;
use std::cell::RefCell;
use std::mem::size_of;
use std::ptr::NonNull;
use thrust_core::{Error, Result, bytemuck::cast_slice};
use thrust_platform::MetalSurface;
use thrust_raster::{Canvas, Quad};

const SOURCE: &str = include_str!("../shaders/paint.metal");
const COPIES: usize = 3;
const FRAMES_AHEAD: usize = COPIES - 1;

pub struct MetalCanvas {
    gpu: Gpu,
    surface: Option<MetalSurface>,
    recorder: RefCell<Recorder>,
    pipeline: Pipeline,
    pass: Retained<MTLRenderPassDescriptor>,
    buffers: Vec<RawBuffer>,
    next: usize,
    letters: RawTexture,
    pictures: RawTexture,
    side: usize,
    art_side: usize,
    size: [u32; 2],
}

fn pipeline(gpu: &Gpu, format: MTLPixelFormat) -> Result<Pipeline> {
    let library = gpu
        .newLibraryWithSource_options_error(&NSString::from_str(SOURCE), None)
        .map_err(failed("paint"))?;
    let function = |name: &str| {
        library
            .newFunctionWithName(&NSString::from_str(name))
            .ok_or_else(|| Error::new("metal.shader", format!("no function {name}")))
    };
    let descriptor = MTLRenderPipelineDescriptor::new();
    let vertex = function("paint_vertex")?;
    descriptor.setVertexFunction(Some(&vertex));
    let fragment = function("paint_fragment")?;
    descriptor.setFragmentFunction(Some(&fragment));
    let color = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
    color.setPixelFormat(format);
    color.setBlendingEnabled(true);
    color.setSourceRGBBlendFactor(MTLBlendFactor::SourceAlpha);
    color.setDestinationRGBBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
    color.setSourceAlphaBlendFactor(MTLBlendFactor::One);
    color.setDestinationAlphaBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
    gpu.newRenderPipelineStateWithDescriptor_error(&descriptor)
        .map_err(failed("paint"))
}

fn texture(
    gpu: &Gpu,
    format: MTLPixelFormat,
    size: [usize; 2],
    usage: MTLTextureUsage,
) -> Result<RawTexture> {
    let descriptor = MTLTextureDescriptor::new();
    descriptor.setPixelFormat(format);
    unsafe {
        descriptor.setWidth(size[0]);
        descriptor.setHeight(size[1]);
    }
    descriptor.setUsage(usage);
    descriptor.setStorageMode(MTLStorageMode::Private);
    gpu.newTextureWithDescriptor(&descriptor)
        .ok_or_else(|| memory("a painted picture"))
}

fn area(width: usize, height: usize) -> MTLSize {
    MTLSize {
        width,
        height,
        depth: 1,
    }
}

impl MetalCanvas {
    pub(crate) fn on(
        context: MetalContext,
        format: MTLPixelFormat,
        letters: usize,
        quads: usize,
    ) -> Result<Self> {
        autoreleasepool(|_| {
            let MetalContext { gpu, surface } = context;
            let pass = MTLRenderPassDescriptor::new();
            let color = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };
            color.setLoadAction(MTLLoadAction::Clear);
            color.setStoreAction(MTLStoreAction::Store);
            color.setClearColor(MTLClearColor {
                red: 0.0,
                green: 0.0,
                blue: 0.0,
                alpha: 1.0,
            });
            let bytes = (quads * size_of::<Quad>()).max(16);
            let buffers = (0..COPIES).map(|_| shared_buffer(&gpu, bytes));
            let canvas = Self {
                recorder: RefCell::new(Recorder::new(&gpu)?),
                pipeline: pipeline(&gpu, format)?,
                pass,
                buffers: buffers.collect::<Result<_>>()?,
                next: 0,
                letters: texture(
                    &gpu,
                    MTLPixelFormat::R8Unorm,
                    [letters; 2],
                    MTLTextureUsage::ShaderRead,
                )?,
                pictures: texture(
                    &gpu,
                    MTLPixelFormat::RGBA8Unorm,
                    [1; 2],
                    MTLTextureUsage::ShaderRead,
                )?,
                side: letters,
                art_side: 1,
                size: [0; 2],
                gpu,
                surface,
            };
            let whole = [0, 0, letters, letters];
            canvas.upload((&canvas.letters, letters, 1), whole, &vec![0; letters * letters])?;
            Ok(canvas)
        })
    }

    fn draw(
        &mut self,
        target: &ProtocolObject<dyn MTLTexture>,
        size: [u32; 2],
        quads: &[Quad],
    ) -> Result<()> {
        let next = self.fill(quads)?;
        let recorder = self.recorder.get_mut();
        recorder.end_copies();
        let color = unsafe { self.pass.colorAttachments().objectAtIndexedSubscript(0) };
        color.setTexture(Some(target));
        let encoder = recorder
            .commands()?
            .renderCommandEncoderWithDescriptor(&self.pass);
        color.setTexture(None);
        let encoder = encoder.ok_or_else(|| Error::new("metal.memory", "no render encoder"))?;
        self.lay(&encoder, next, size, quads.len());
        encoder.endEncoding();
        Ok(())
    }

    fn fill(&mut self, quads: &[Quad]) -> Result<usize> {
        self.recorder.get_mut().finish(FRAMES_AHEAD);
        let now = self.next;
        self.next = (now + 1) % COPIES;
        fill(&self.buffers[now], 0, cast_slice(quads))?;
        Ok(now)
    }

    fn lay(&self, encoder: &Encoder, buffer: usize, size: [u32; 2], count: usize) {
        if count == 0 {
            return;
        }
        let pixel = size.map(|side| 1.0 / side.max(1) as f32);
        encoder.setRenderPipelineState(&self.pipeline);
        unsafe {
            encoder.setVertexBuffer_offset_atIndex(Some(&self.buffers[buffer]), 0, 0);
            encoder.setVertexBytes_length_atIndex(NonNull::from(&pixel).cast(), size_of_val(&pixel), 1);
            encoder.setFragmentTexture_atIndex(Some(&self.letters), 0);
            encoder.setFragmentTexture_atIndex(Some(&self.pictures), 1);
            encoder.drawPrimitives_vertexStart_vertexCount_instanceCount(
                MTLPrimitiveType::TriangleStrip,
                0,
                4,
                count,
            );
        }
    }

    pub(crate) fn draw_into(&mut self, encoder: &Encoder, size: [u32; 2], quads: &[Quad]) -> Result<()> {
        let next = self.fill(quads)?;
        self.lay(encoder, next, size, quads.len());
        Ok(())
    }

    pub(crate) fn send_letters(&mut self) {
        let recorder = self.recorder.get_mut();
        recorder.submit(false);
        recorder.finish(0);
    }

    fn upload(
        &self,
        (texture, side, depth): (&RawTexture, usize, usize),
        [x, y, width, height]: [usize; 4],
        pixels: &[u8],
    ) -> Result<()> {
        if x + width > side || y + height > side || pixels.len() != width * height * depth {
            return Err(Error::new("metal.memory", "a letter does not fit its texture"));
        }
        if pixels.is_empty() {
            return Ok(());
        }
        let mut recorder = self.recorder.borrow_mut();
        let (staging, offset) = recorder.stage(pixels.len())?;
        fill(&staging, offset, pixels)?;
        unsafe {
            recorder
                .copies()?
                .copyFromBuffer_sourceOffset_sourceBytesPerRow_sourceBytesPerImage_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                    &staging,
                    offset,
                    width * depth,
                    pixels.len(),
                    area(width, height),
                    texture,
                    0,
                    0,
                    MTLOrigin { x, y, z: 0 },
                );
        }
        Ok(())
    }

    fn read(&mut self, target: &ProtocolObject<dyn MTLTexture>, size: [usize; 2]) -> Result<Vec<u8>> {
        let bytes = size[0] * size[1] * 4;
        let buffer = self
            .gpu
            .newBufferWithLength_options(bytes, MTLResourceOptions::StorageModeShared)
            .ok_or_else(|| memory("a picture"))?;
        let recorder = self.recorder.get_mut();
        unsafe {
            recorder
                .copies()?
                .copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toBuffer_destinationOffset_destinationBytesPerRow_destinationBytesPerImage(
                    target,
                    0,
                    0,
                    MTLOrigin { x: 0, y: 0, z: 0 },
                    area(size[0], size[1]),
                    &buffer,
                    0,
                    size[0] * 4,
                    bytes,
                );
        }
        let before = recorder.problems;
        recorder.submit(true);
        recorder.finish(0);
        if recorder.problems > before {
            return Err(Error::new("metal.call", "picture: the GPU reported an error"));
        }
        let start: NonNull<u8> = buffer.contents().cast();
        let mut pixels = unsafe { std::slice::from_raw_parts(start.as_ptr(), bytes) }.to_vec();
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
            pixel[3] = 255;
        }
        Ok(pixels)
    }
}

impl Canvas for MetalCanvas {
    type Context = MetalContext;

    fn new(context: MetalContext, letters: usize, quads: usize) -> Result<Self> {
        Self::on(context, SCREEN, letters, quads)
    }

    fn write_letters(&self, place: [usize; 4], pixels: &[u8]) -> Result<()> {
        autoreleasepool(|_| self.upload((&self.letters, self.side, 1), place, pixels))
    }

    fn open_pictures(&mut self, side: usize) -> Result<()> {
        autoreleasepool(|_| {
            let format = MTLPixelFormat::RGBA8Unorm;
            self.pictures = texture(&self.gpu, format, [side; 2], MTLTextureUsage::ShaderRead)?;
            self.art_side = side;
            Ok(())
        })
    }

    fn write_picture(&self, place: [usize; 4], pixels: &[u8]) -> Result<()> {
        autoreleasepool(|_| self.upload((&self.pictures, self.art_side, 4), place, pixels))
    }

    fn present(&mut self, size: [u32; 2], quads: &[Quad]) -> Result<()> {
        autoreleasepool(|_| {
            let Some(surface) = &self.surface else {
                return Ok(());
            };
            if self.size != size {
                surface.fit(size);
                self.size = size;
            }
            let Some(drawable) = surface.layer().nextDrawable() else {
                return Ok(());
            };
            self.draw(&drawable.texture(), size, quads)?;
            let recorder = self.recorder.get_mut();
            let drawable: &ProtocolObject<dyn MTLDrawable> = ProtocolObject::from_ref(&*drawable);
            recorder.commands()?.presentDrawable(drawable);
            recorder.submit(true);
            Ok(())
        })
    }

    fn picture(&mut self, size: [u32; 2], quads: &[Quad]) -> Result<Vec<u8>> {
        autoreleasepool(|_| {
            let sides = size.map(|side| side.max(1) as usize);
            let target = texture(&self.gpu, SCREEN, sides, MTLTextureUsage::RenderTarget)?;
            self.draw(&target, size, quads)?;
            self.read(&target, sides)
        })
    }

    fn describe(&self) -> String {
        format!("{}, Metal", self.gpu.name())
    }

    fn problems(&self) -> u32 {
        self.recorder.borrow().problems
    }
}

#[cfg(test)]
mod tests {
    use crate::{MetalConfig, MetalContext, Painter};
    use thrust_platform::system_font;

    fn painter(capacity: usize) -> Option<Painter> {
        let (Ok(context), Some(font)) = (MetalContext::offscreen(MetalConfig::default()), system_font())
        else {
            println!("skipped, no Metal or no font");
            return None;
        };
        Some(Painter::new(context, font, capacity).expect("painter"))
    }

    #[test]
    fn rectangles_cover_their_pixels_in_order() {
        let Some(mut painter) = painter(8) else { return };
        painter.begin();
        painter.rect([0.0, 0.0, 16.0, 8.0], [10, 20, 30, 255]);
        painter.rect([2.0, 1.0, 3.0, 2.0], [200, 100, 50, 255]);
        let pixels = painter.picture([16, 8]).expect("picture");
        for y in 0..8 {
            for x in 0..16 {
                let inside = (2..5).contains(&x) && (1..3).contains(&y);
                let wanted = if inside { [200, 100, 50] } else { [10, 20, 30] };
                let start = (y * 16 + x) * 4;
                assert_eq!(pixels[start..start + 3], wanted, "{x} {y}");
            }
        }
        assert_eq!(painter.problems(), 0);
    }

    #[test]
    fn long_lines_end_with_an_ellipsis_inside_the_limit() {
        let Some(mut painter) = painter(64) else { return };
        painter.begin();
        let text = "Документы and more";
        let whole = painter.width(text, 16).expect("width");
        assert_eq!(
            painter.text(text, [0.0; 2], 16, [255; 4], whole).expect("text"),
            whole
        );
        painter.begin();
        let short = painter.text(text, [0.0; 2], 16, [255; 4], 60.0).expect("text");
        assert!(short > 40.0 && short <= 60.0, "{short}");
        let pixels = painter.picture([128, 24]).expect("picture");
        let lit =
            |from: usize, to: usize| (0..24).any(|y| (from..to).any(|x| pixels[(y * 128 + x) * 4] > 100));
        assert!(lit(0, 60) && !lit(62, 128));
        assert_eq!(painter.problems(), 0);
    }

    #[test]
    fn what_does_not_fit_is_counted() {
        let Some(mut painter) = painter(2) else { return };
        painter.begin();
        for _ in 0..5 {
            painter.rect([0.0, 0.0, 1.0, 1.0], [255; 4]);
        }
        assert_eq!(painter.lost(), 3);
    }
}
