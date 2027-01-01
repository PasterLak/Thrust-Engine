use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::ProtocolObject;
#[cfg(target_os = "macos")]
use objc2_metal::MTLCopyAllDevices;
use objc2_metal::{MTLCreateSystemDefaultDevice, MTLDevice, MTLGPUFamily, MTLPixelFormat};
use thrust_asset::TextureCoding;
use thrust_core::{Error, Result};
use thrust_platform::{MetalSurface, Window};
use thrust_raster::backend::Limits;

pub(crate) type Gpu = Retained<ProtocolObject<dyn MTLDevice>>;
pub(crate) const SCREEN: MTLPixelFormat = MTLPixelFormat::BGRA8Unorm;
const LARGEST_TEXTURE: u32 = 16_384;
const UNIFORM_ALIGNMENT: usize = 256;

#[derive(Clone, Copy, Debug)]
pub struct MetalConfig {
    pub vertical_sync: bool,
    pub low_power: bool,
}

pub struct MetalContext {
    pub(crate) gpu: Gpu,
    pub(crate) surface: Option<MetalSurface>,
}

impl Default for MetalConfig {
    fn default() -> Self {
        Self {
            vertical_sync: true,
            low_power: false,
        }
    }
}

#[cfg(target_os = "macos")]
fn saving(config: MetalConfig) -> Option<Gpu> {
    let wanted = config.low_power;
    wanted.then(|| MTLCopyAllDevices().iter().find(|gpu| gpu.isLowPower()))?
}

#[cfg(target_os = "ios")]
fn saving(_: MetalConfig) -> Option<Gpu> {
    None
}

fn usual() -> Option<Gpu> {
    MTLCreateSystemDefaultDevice()
}

fn choose(config: MetalConfig) -> Result<Gpu> {
    saving(config)
        .or_else(usual)
        .ok_or_else(|| Error::new("metal.context", "this computer has no Metal device"))
}

impl MetalContext {
    pub fn for_window(window: &Window, config: MetalConfig) -> Result<Self> {
        autoreleasepool(|_| {
            let gpu = choose(config)?;
            let surface = MetalSurface::for_window(window)?;
            let layer = surface.layer();
            layer.setDevice(Some(&gpu));
            layer.setPixelFormat(SCREEN);
            layer.setFramebufferOnly(true);
            #[cfg(target_os = "macos")]
            layer.setDisplaySyncEnabled(config.vertical_sync);
            layer.setOpaque(true);
            Ok(Self {
                gpu,
                surface: Some(surface),
            })
        })
    }

    pub fn offscreen(config: MetalConfig) -> Result<Self> {
        autoreleasepool(|_| {
            Ok(Self {
                gpu: choose(config)?,
                surface: None,
            })
        })
    }
}

pub(crate) fn limits(gpu: &Gpu, wanted: Option<TextureCoding>) -> Result<Limits> {
    let blocks = cfg!(target_os = "macos") && gpu.supportsBCTextureCompression();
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
        hides_covered: gpu.supportsFamily(MTLGPUFamily::Apple1),
        exact_timer: true,
        studio: true,
        shelter: true,
        effects: true,
        films: true,
        particles: true,
    })
}
