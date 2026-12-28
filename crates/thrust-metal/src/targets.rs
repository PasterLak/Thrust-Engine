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
    pub cover: PassPlan,
    mirror: Option<Mirror>,
    pub film: Option<Mirror>,
    room: Room,
    pub on_screen: bool,
    pub bytes: usize,
}

pub(crate) struct Shadows {
    pub side: u32,
    pub map: RawTexture,
    pub layers: Vec<PassPlan>,
    pub bytes: usize,
}

#[derive(Clone, Copy)]
pub(crate) struct Image {
    pub format: MTLPixelFormat,
    pub size: [u32; 2],
    pub samples: u32,
    pub layers: u32,
    pub levels: u32,
    pub cube: bool,
    pub passing: bool,
    pub stored: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kept {
    Color,
    Depth,
    Opening,
    Rest,
}

pub(crate) struct Mirror {
    pub size: [u32; 2],
    pub picture: RawTexture,
    pub scene: PassPlan,
    bytes: usize,
}

pub(crate) struct Probe {
    pub side: u32,
    pub map: RawTexture,
    pub face: RawTexture,
    pub scene: PassPlan,
    pub bytes: usize,
}

struct Room {
    many: Option<RawTexture>,
    depth: RawTexture,
    bytes: usize,
}

pub(crate) fn shadow_format(quality: &Quality) -> MTLPixelFormat {
    if quality.shadow_side > 1024 {
        MTLPixelFormat::Depth32Float
    } else {
        MTLPixelFormat::Depth16Unorm
    }
}

impl Image {
    pub fn flat(size: [u32; 2]) -> Self {
        Self {
            format: PICTURE,
            size,
            samples: 1,
            layers: 0,
            levels: 1,
            cube: false,
            passing: false,
            stored: false,
        }
    }
}

pub(crate) fn area(size: [u32; 2]) -> usize {
    size[0] as usize * size[1] as usize * 4
}

fn share(size: [u32; 2], scale: f32) -> [u32; 2] {
    size.map(|side| ((side as f32 * scale).round() as u32).max(1))
}

pub(crate) fn image(gpu: &Gpu, image: &Image) -> Result<RawTexture> {
    let descriptor = MTLTextureDescriptor::new();
    let kind = match (image.samples > 1, image.layers > 0) {
        _ if image.cube => MTLTextureType::TypeCube,
        (true, _) => MTLTextureType::Type2DMultisample,
        (false, true) => MTLTextureType::Type2DArray,
        (false, false) => MTLTextureType::Type2D,
    };
    descriptor.setTextureType(kind);
    descriptor.setPixelFormat(image.format);
    unsafe {
        descriptor.setWidth(image.size[0] as usize);
        descriptor.setHeight(image.size[1] as usize);
        descriptor.setMipmapLevelCount(image.levels as usize);
        descriptor.setSampleCount(image.samples as usize);
        descriptor.setArrayLength(image.layers.max(1) as usize);
    }
    if image.passing && !image.stored {
        descriptor.setUsage(MTLTextureUsage::RenderTarget);
    } else {
        descriptor.setUsage(MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead);
    }
    let tiled = image.passing && !image.stored && gpu.supportsFamily(MTLGPUFamily::Apple1);
    descriptor.setStorageMode(if tiled {
        MTLStorageMode::Memoryless
    } else {
        MTLStorageMode::Private
    });
    gpu.newTextureWithDescriptor(&descriptor)
        .ok_or_else(|| memory("a render target"))
}

impl Room {
    fn new(gpu: &Gpu, size: [u32; 2], quality: &Quality, stored: bool) -> Result<Self> {
        let passing = Image {
            samples: quality.samples,
            passing: true,
            stored,
            ..Image::flat(size)
        };
        let depth = Image {
            format: DEPTH,
            ..passing
        };
        let many = (quality.samples > 1).then(|| image(gpu, &passing));
        let samples = quality.samples as usize;
        Ok(Self {
            bytes: area(size) * if samples > 1 { samples * 2 } else { 1 },
            many: many.transpose()?,
            depth: image(gpu, &depth)?,
        })
    }

    fn plan(&self, picture: &RawTexture, kept: Kept, single: Option<&RawTexture>) -> PassPlan {
        let scene = MTLRenderPassDescriptor::new();
        let color = unsafe { scene.colorAttachments().objectAtIndexedSubscript(0) };
        color.setLoadAction(if kept == Kept::Rest {
            MTLLoadAction::Load
        } else {
            MTLLoadAction::DontCare
        });
        if let Some(many) = self.many.as_ref().filter(|_| kept == Kept::Opening) {
            color.setTexture(Some(many));
            color.setStoreAction(MTLStoreAction::Store);
        } else if let Some(many) = &self.many {
            color.setTexture(Some(many));
            color.setResolveTexture(Some(picture));
            color.setStoreAction(MTLStoreAction::MultisampleResolve);
        } else {
            color.setTexture(Some(picture));
            color.setStoreAction(MTLStoreAction::Store);
        }
        let below = scene.depthAttachment();
        below.setTexture(Some(&self.depth));
        below.setLoadAction(if kept == Kept::Rest {
            MTLLoadAction::Load
        } else {
            MTLLoadAction::Clear
        });
        below.setClearDepth(0.0);
        let resolved = single.filter(|_| kept != Kept::Color);
        below.setResolveTexture(resolved.map(|single| &**single));
        below.setStoreAction(match (kept, resolved) {
            (Kept::Color, _) => MTLStoreAction::DontCare,
            (Kept::Opening, Some(_)) => MTLStoreAction::StoreAndMultisampleResolve,
            (_, Some(_)) => MTLStoreAction::MultisampleResolve,
            (_, None) => MTLStoreAction::Store,
        });
        scene
    }
}

impl Probe {
    pub fn new(gpu: &Gpu, side: u32, quality: &Quality) -> Result<Self> {
        let flat = Image::flat([side; 2]);
        let map = Image {
            levels: side.ilog2().saturating_sub(1).max(1),
            cube: true,
            ..flat
        };
        let (map, face) = (image(gpu, &map)?, image(gpu, &flat)?);
        let room = Room::new(gpu, [side; 2], quality, false)?;
        Ok(Self {
            side,
            scene: room.plan(&face, Kept::Color, None),
            bytes: room.bytes + area([side; 2]) * 9,
            face,
            map,
        })
    }
}

impl Mirror {
    fn new(gpu: &Gpu, size: [u32; 2], quality: &Quality) -> Result<Self> {
        let picture = image(gpu, &Image::flat(size))?;
        let room = Room::new(gpu, size, quality, false)?;
        Ok(Self {
            size,
            scene: room.plan(&picture, Kept::Color, None),
            bytes: room.bytes + area(size),
            picture,
        })
    }
}

impl Targets {
    pub fn new(gpu: &Gpu, output: [u32; 2], quality: &Quality, windowed: bool) -> Result<Self> {
        let output = output.map(|side| side.max(1));
        let inner = share(output, quality.render_scale);
        let picture = image(gpu, &Image::flat(inner))?;
        let looks = quality.occlusion || quality.motion_blur > 0;
        let room = Room::new(gpu, inner, quality, looks)?;
        let scene = room.plan(&picture, Kept::Color, None);
        let mut bytes = room.bytes + area(inner);
        let mut mirror = None;
        if quality.mirror_scale > 0.0 {
            let made = Mirror::new(gpu, share(inner, quality.mirror_scale), quality)?;
            bytes += made.bytes;
            mirror = Some(made);
        }

        let screen = if !windowed && inner != output {
            Some(image(gpu, &Image::flat(output))?)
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
        let cover = MTLRenderPassDescriptor::new();
        let color = unsafe { cover.colorAttachments().objectAtIndexedSubscript(0) };
        color.setLoadAction(MTLLoadAction::Load);
        color.setStoreAction(MTLStoreAction::Store);
        color.setTexture(Some(&picture));
        Ok(Self {
            inner,
            output,
            bytes: bytes + screen.as_ref().map_or(0, |_| area(output)),
            mirror,
            cover,
            picture,
            screen,
            scene,
            copy,
            room,
            film: None,
            on_screen: false,
        })
    }

    pub fn finished(&self) -> &RawTexture {
        let screen = self.screen.as_ref().filter(|_| self.on_screen);
        screen.unwrap_or(&self.picture)
    }

    pub fn plan(&self, kept: Kept, single: Option<&RawTexture>) -> PassPlan {
        self.room.plan(&self.picture, kept, single)
    }

    pub fn depth(&self) -> &RawTexture {
        &self.room.depth
    }

    pub fn prepare_screen(&mut self, gpu: &Gpu) -> Result<()> {
        if self.screen.is_none() {
            let screen = image(gpu, &Image::flat(self.output))?;
            let color = unsafe { self.copy.colorAttachments().objectAtIndexedSubscript(0) };
            color.setTexture(Some(&screen));
            self.bytes += area(self.output);
            self.screen = Some(screen);
        }
        Ok(())
    }

    pub fn prepare_film(&mut self, gpu: &Gpu, size: [u32; 2], quality: &Quality) -> Result<()> {
        if self.film.as_ref().is_some_and(|film| film.size == size) {
            return Ok(());
        }
        self.bytes -= self.film.take().map_or(0, |film| film.bytes);
        let film = Mirror::new(gpu, size, quality)?;
        self.bytes += film.bytes;
        self.film = Some(film);
        Ok(())
    }

    pub fn mirror_size(&self) -> [u32; 2] {
        self.mirror.as_ref().map_or(self.inner, |mirror| mirror.size)
    }

    pub fn mirror_scene(&self) -> &PassPlan {
        self.mirror.as_ref().map_or(&self.scene, |mirror| &mirror.scene)
    }

    pub fn mirror_picture(&self) -> Option<&RawTexture> {
        self.mirror.as_ref().map(|mirror| &mirror.picture)
    }
}

impl Shadows {
    pub fn new(gpu: &Gpu, quality: &Quality) -> Result<Self> {
        let (side, count) = (quality.shadow_side, quality.shadow_cascades);
        Self::with(gpu, shadow_format(quality), side, count)
    }

    pub fn with(gpu: &Gpu, format: MTLPixelFormat, side: u32, count: u32) -> Result<Self> {
        let map = Image {
            format,
            layers: count,
            ..Image::flat([side; 2])
        };
        let map = image(gpu, &map)?;
        let layers = (0..count).map(|layer| {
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
            side,
            layers: layers.collect(),
            bytes: side as usize * side as usize * count as usize * texel,
            map,
        })
    }
}
