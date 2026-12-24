#![allow(unsafe_code)]

use crate::context::Gpu;
use crate::recorder::memory;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::{
    MTLClearColor, MTLDevice, MTLGPUFamily, MTLLoadAction, MTLPixelFormat, MTLRenderPassDescriptor,
    MTLStorageMode, MTLStoreAction, MTLTexture, MTLTextureDescriptor, MTLTextureType, MTLTextureUsage,
};
use thrust_core::Result;
use thrust_raster::Quality;

pub(crate) type RawTexture = Retained<ProtocolObject<dyn MTLTexture>>;
pub(crate) type PassPlan = Retained<MTLRenderPassDescriptor>;
pub(crate) const PICTURE: MTLPixelFormat = MTLPixelFormat::RGBA8Unorm;
pub(crate) const DEPTH: MTLPixelFormat = MTLPixelFormat::Depth32Float;

pub(crate) struct Targets {
    pub inner: [u32; 2],
    pub output: [u32; 2],
    pub picture: RawTexture,
    pub screen: Option<RawTexture>,
    pub scene: PassPlan,
    pub copy: PassPlan,
    pub bytes: usize,
}

pub(crate) struct Shadows {
    pub map: RawTexture,
    pub layers: Vec<PassPlan>,
    pub bytes: usize,
}

struct Image {
    format: MTLPixelFormat,
    size: [u32; 2],
    samples: u32,
    layers: u32,
    passing: bool,
}

pub(crate) fn shadow_format(quality: &Quality) -> MTLPixelFormat {
    if quality.shadow_side > 1024 {
        MTLPixelFormat::Depth32Float
    } else {
        MTLPixelFormat::Depth16Unorm
    }
}

fn image(gpu: &Gpu, image: &Image) -> Result<RawTexture> {
    let descriptor = MTLTextureDescriptor::new();
    let kind = match (image.samples > 1, image.layers > 0) {
        (true, _) => MTLTextureType::Type2DMultisample,
        (false, true) => MTLTextureType::Type2DArray,
        (false, false) => MTLTextureType::Type2D,
    };
    descriptor.setTextureType(kind);
    descriptor.setPixelFormat(image.format);
    unsafe {
        descriptor.setWidth(image.size[0] as usize);
        descriptor.setHeight(image.size[1] as usize);
        descriptor.setSampleCount(image.samples as usize);
        descriptor.setArrayLength(image.layers.max(1) as usize);
    }
    if image.passing {
        descriptor.setUsage(MTLTextureUsage::RenderTarget);
    } else {
        descriptor.setUsage(MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead);
    }
    let tiled = image.passing && gpu.supportsFamily(MTLGPUFamily::Apple1);
    descriptor.setStorageMode(if tiled {
        MTLStorageMode::Memoryless
    } else {
        MTLStorageMode::Private
    });
    gpu.newTextureWithDescriptor(&descriptor)
        .ok_or_else(|| memory("a render target"))
}

impl Targets {
    pub fn new(gpu: &Gpu, output: [u32; 2], quality: &Quality, windowed: bool) -> Result<Self> {
        let output = output.map(|side| side.max(1));
        let inner = output.map(|side| ((side as f32 * quality.render_scale).round() as u32).max(1));
        let flat = |size| Image {
            format: PICTURE,
            size,
            samples: 1,
            layers: 0,
            passing: false,
        };
        let picture = image(gpu, &flat(inner))?;
        let depth = image(
            gpu,
            &Image {
                format: DEPTH,
                samples: quality.samples,
                passing: true,
                ..flat(inner)
            },
        )?;
        let scene = MTLRenderPassDescriptor::new();
        let color = unsafe { scene.colorAttachments().objectAtIndexedSubscript(0) };
        color.setLoadAction(MTLLoadAction::DontCare);
        if quality.samples > 1 {
            let many = image(
                gpu,
                &Image {
                    samples: quality.samples,
                    passing: true,
                    ..flat(inner)
                },
            )?;
            color.setTexture(Some(&many));
            color.setResolveTexture(Some(&picture));
            color.setStoreAction(MTLStoreAction::MultisampleResolve);
        } else {
            color.setTexture(Some(&picture));
            color.setStoreAction(MTLStoreAction::Store);
        }
        let below = scene.depthAttachment();
        below.setTexture(Some(&depth));
        below.setLoadAction(MTLLoadAction::Clear);
        below.setClearDepth(0.0);
        below.setStoreAction(MTLStoreAction::DontCare);

        let screen = if !windowed && inner != output {
            Some(image(gpu, &flat(output))?)
        } else {
            None
        };
        let copy = MTLRenderPassDescriptor::new();
        let color = unsafe { copy.colorAttachments().objectAtIndexedSubscript(0) };
        color.setLoadAction(MTLLoadAction::DontCare);
        color.setClearColor(MTLClearColor {
            red: 0.0,
            green: 0.0,
            blue: 0.0,
            alpha: 1.0,
        });
        color.setStoreAction(MTLStoreAction::Store);
        color.setTexture(screen.as_deref());
        let area = |size: [u32; 2]| size[0] as usize * size[1] as usize * 4;
        let samples = quality.samples as usize;
        let many = if samples > 1 { samples * 2 } else { 1 };
        Ok(Self {
            inner,
            output,
            bytes: area(inner) * (1 + many) + screen.as_ref().map_or(0, |_| area(output)),
            picture,
            screen,
            scene,
            copy,
        })
    }

    pub fn finished(&self) -> &RawTexture {
        self.screen.as_ref().unwrap_or(&self.picture)
    }
}

impl Shadows {
    pub fn new(gpu: &Gpu, quality: &Quality) -> Result<Self> {
        let format = shadow_format(quality);
        let side = quality.shadow_side;
        let map = image(
            gpu,
            &Image {
                format,
                size: [side; 2],
                samples: 1,
                layers: quality.shadow_cascades,
                passing: false,
            },
        )?;
        let layers = (0..quality.shadow_cascades).map(|layer| {
            let plan = MTLRenderPassDescriptor::new();
            let depth = plan.depthAttachment();
            depth.setTexture(Some(&map));
            depth.setSlice(layer as usize);
            depth.setLoadAction(MTLLoadAction::Clear);
            depth.setClearDepth(1.0);
            depth.setStoreAction(MTLStoreAction::Store);
            plan
        });
        let texel = if format == MTLPixelFormat::Depth16Unorm {
            2
        } else {
            4
        };
        Ok(Self {
            layers: layers.collect(),
            bytes: side as usize * side as usize * quality.shadow_cascades as usize * texel,
            map,
        })
    }
}
