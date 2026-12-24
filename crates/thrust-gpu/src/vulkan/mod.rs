mod accel;
mod accel_batch;
mod commands;
mod context;
mod device;
#[cfg(all(feature = "dlss", windows))]
mod dlss;
mod heap;
mod host;
mod memory;
#[cfg(all(feature = "dlss", windows))]
mod neural;
mod pipeline_cache;
mod raster;
mod resources;
mod shapes;
mod stand_in;
mod streaming;
mod swapchain;
mod sync;
mod upload;

pub use commands::Commands;
pub use context::SharedWindow;
pub use device::Gpu;
#[cfg(all(feature = "dlss", windows))]
pub use dlss::{DlssGuides, DlssInputs, DlssMode};
pub use host::{DeviceHost, HostImage, NativeDevice};
#[cfg(all(feature = "dlss", windows))]
pub use neural::NeuralInputs;
pub(crate) use shapes::{ShapePlan, Structure};
pub use stand_in::StandIn;
pub use upload::Uploader;

use ash::vk;
use thrust_core::Error;

pub(crate) fn failed(context: &'static str) -> impl FnOnce(vk::Result) -> Error {
    move |result| {
        let code = if result == vk::Result::ERROR_DEVICE_LOST {
            "gpu.device_lost"
        } else {
            "gpu.vulkan"
        };
        Error::new(code, format!("{context}: {result:?}"))
    }
}
