#![allow(unsafe_code)]

mod accel;
mod accel_batch;
mod commands;
mod context;
mod device;
#[cfg(all(feature = "dlss", windows))]
mod dlss;
mod groups;
mod heap;
mod memory;
#[cfg(all(feature = "dlss", windows))]
mod neural;
mod pipelines;
mod ranges;
mod raster;
mod resources;
mod streaming;
mod swapchain;
mod sync;
mod upload;

pub use accel::{BlasGeometry, BlasId};
pub use commands::{Commands, Dispatch, Groups, PassTiming, Resource};
pub use context::SharedWindow;
pub use device::{Gpu, GpuCaps, GpuConfig, PipelineId};
#[cfg(all(feature = "dlss", windows))]
pub use dlss::{DlssGuides, DlssInputs, DlssMode};
pub use groups::Group;
pub use heap::{HeapId, ImageNeeds, ImagePlace};
#[cfg(all(feature = "dlss", windows))]
pub use neural::NeuralInputs;
pub use raster::{Blend, DrawPipeline, Drawing, MeshDraw, MeshPipeline, Raster};
pub use resources::{BufferId, BufferKind, Format, ImageDesc, ImageId};
pub use streaming::ImageUpload;
pub use swapchain::Pacing;
pub use sync::{Usage, UsageSet};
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
