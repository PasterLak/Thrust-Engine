use openxr as xr;
use thrust_core::Result;
use thrust_gpu::{Gpu, HostImage};

pub trait Drawing {
    type Graphics: xr::Graphics<Format = u32>;
    type Target: Copy;
    const SRGB: u32;

    fn target(
        image: &<Self::Graphics as xr::Graphics>::SwapchainImage,
        layer: u32,
        size: [u32; 2],
    ) -> Self::Target;
    fn claim(&self) -> Result<()>;
    fn settle(&self);
}

impl Drawing for Gpu {
    type Graphics = xr::Vulkan;
    type Target = HostImage;
    const SRGB: u32 = 43;

    fn target(image: &u64, layer: u32, size: [u32; 2]) -> HostImage {
        unsafe { HostImage::new(*image, layer, size) }
    }

    fn claim(&self) -> Result<()> {
        Ok(())
    }

    fn settle(&self) {
        let _ = self.wait_idle();
    }
}

pub struct Apart;

impl Drawing for Apart {
    type Graphics = xr::Vulkan;
    type Target = HostImage;
    const SRGB: u32 = Gpu::SRGB;

    fn target(image: &u64, layer: u32, size: [u32; 2]) -> HostImage {
        Gpu::target(image, layer, size)
    }

    fn claim(&self) -> Result<()> {
        Ok(())
    }

    fn settle(&self) {}
}
