#![allow(unsafe_code)]

mod accel;
mod accel_batch;
mod commands;
mod context;
mod device;
#[cfg(all(feature = "dlss", windows))]
mod dlss;
mod extras;
#[cfg(all(feature = "upscalers", windows))]
mod fsr;
mod heap;
mod host;
mod memory;
#[cfg(all(feature = "dlss", windows))]
mod neural;
mod pipeline_cache;
mod pipelines;
mod pool;
mod progress;
mod ranges;
mod raster;
mod resources;
mod scope;
mod stand_in;
mod streaming;
mod swapchain;
mod sync;
mod upload;
mod upscaler;
#[cfg(all(feature = "upscalers", windows))]
mod xess;

pub use accel::{BlasGeometry, BlasId};
pub use commands::{Commands, Dispatch, Groups, PassTiming, Resource};
pub use context::SharedWindow;
pub use device::{Gpu, GpuCaps, GpuConfig, PipelineId};
#[cfg(all(feature = "dlss", windows))]
pub use dlss::{DlssGuides, DlssInputs, DlssMode};
pub use heap::{HeapId, ImageNeeds, ImagePlace};
pub use host::{DeviceHost, HostImage, NativeDevice};
#[cfg(all(feature = "dlss", windows))]
pub use neural::NeuralInputs;
pub use pool::{PoolSize, PooledMesh, PooledPart};
pub use progress::PipelineProgress;
pub use ranges::Ranges;
pub use raster::{Blend, DrawPipeline, Drawing, MeshDraw, MeshPipeline, Overlay, Raster};
pub use resources::{BufferId, BufferKind, Format, ImageDesc, ImageId};
pub use scope::Scope;
pub use stand_in::StandIn;
pub use streaming::ImageUpload;
pub use swapchain::Pacing;
pub use sync::{Usage, UsageSet};
pub use upload::Uploader;
pub use upscaler::{UpscalerInputs, UpscalerQuality, UpscalerVendor};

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
