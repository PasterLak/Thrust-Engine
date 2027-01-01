#![allow(unsafe_code)]

mod accel;
mod accel_batch;
mod boxes;
mod commands;
mod context;
mod device;
#[cfg(all(feature = "dlss", windows))]
mod dlss;
mod extras;
mod features;
mod foundation;
#[cfg(all(feature = "upscalers", windows))]
mod fsr;
mod heap;
mod host;
mod latency;
mod launch;
mod loss;
mod memory;
#[cfg(all(feature = "dlss", windows))]
mod neural;
mod pipeline_cache;
mod pipelines;
mod pool;
mod present;
mod presenter;
mod progress;
mod raster;
mod reflex;
mod resources;
mod scope;
mod selection;
mod sparse;
mod stand_in;
mod streaming;
mod swapchain;
mod sync;
mod upload;
mod upscaler;
mod watch;
#[cfg(all(feature = "upscalers", windows))]
mod xess;

pub use accel::{BlasGeometry, BlasId};
pub use boxes::BOX_BYTES;
pub use commands::{Commands, Dispatch, Groups, PassTiming, Resource};
pub use context::SharedWindow;
pub use device::{Gpu, GpuCaps, GpuConfig, PipelineId};
#[cfg(all(feature = "dlss", windows))]
pub use dlss::{DlssGuides, DlssInputs, DlssMode};
#[cfg(all(any(feature = "upscalers", feature = "dlss"), windows))]
pub use extras::vendor_folder;
pub use heap::{HeapId, ImageNeeds, ImagePlace};
pub use host::{DeviceHost, HostImage, NativeDevice};
pub use latency::{Latency, LowLatency, PresentRecord};
pub use launch::LaunchKind;
#[cfg(all(feature = "dlss", windows))]
pub use neural::NeuralInputs;
pub use pool::{PoolSize, PooledMesh, PooledPart};
pub use progress::PipelineProgress;
pub use raster::{Blend, DrawPipeline, Drawing, MeshDraw, MeshPipeline, Raster, Tile, Tiles};
pub use resources::{BufferId, BufferKind, Format, ImageDesc, ImageId};
pub use scope::Scope;
pub use sparse::{PAGE_BYTES, PageBind, PageCopy, PageMemory, PagedImage};
pub use stand_in::StandIn;
pub use streaming::ImageUpload;
pub use swapchain::Pacing;
pub use sync::{Usage, UsageSet};
pub use upload::Uploader;
pub use upscaler::{UpscalerInputs, UpscalerQuality, UpscalerVendor};

use ash::vk;
use thrust_core::Error;

pub(crate) const OUT_OF_MEMORY: &str = "gpu.out_of_memory";

pub(crate) fn failed(context: &'static str) -> impl FnOnce(vk::Result) -> Error {
    move |result| {
        let code = match result {
            vk::Result::ERROR_DEVICE_LOST => "gpu.device_lost",
            vk::Result::ERROR_OUT_OF_DEVICE_MEMORY => OUT_OF_MEMORY,
            _ => "gpu.vulkan",
        };
        Error::new(code, format!("{context}: {result:?}"))
    }
}
