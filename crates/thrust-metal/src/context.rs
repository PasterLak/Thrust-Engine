use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::ProtocolObject;
use objc2_metal::{MTLCopyAllDevices, MTLCreateSystemDefaultDevice, MTLDevice, MTLPixelFormat};
use thrust_core::{Error, Result};
use thrust_platform::{MetalSurface, Window};

pub(crate) type Gpu = Retained<ProtocolObject<dyn MTLDevice>>;
pub(crate) const SCREEN: MTLPixelFormat = MTLPixelFormat::BGRA8Unorm;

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

fn choose(config: MetalConfig) -> Result<Gpu> {
    let saving = config
        .low_power
        .then(|| MTLCopyAllDevices().iter().find(|gpu| gpu.isLowPower()));
    saving
        .flatten()
        .or_else(|| MTLCreateSystemDefaultDevice())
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
