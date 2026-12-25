#![allow(unsafe_code)]

mod pool;
mod progress;
mod ranges;
mod scope;
mod types;

#[cfg(any(target_os = "macos", target_os = "ios"))]
mod metal;
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
mod vulkan;

#[cfg(any(target_os = "macos", target_os = "ios"))]
use metal as native;
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
use vulkan as native;

pub use native::{Commands, DeviceHost, Gpu, HostImage, NativeDevice, SharedWindow, StandIn, Uploader};
pub use pool::{PoolSize, PooledMesh, PooledPart};
pub use progress::PipelineProgress;
pub use ranges::Ranges;
pub use scope::Scope;
pub use types::{
    BlasGeometry, BlasId, BufferId, BufferKind, Dispatch, Format, GpuCaps, GpuConfig, Groups, HeapId,
    ImageDesc, ImageId, ImageNeeds, ImagePlace, ImageUpload, MeshDraw, MeshPipeline, Overlay, PassTiming,
    PipelineId, Raster, Resource, Usage, UsageSet,
};
#[cfg(all(feature = "dlss", windows))]
pub use vulkan::{DlssGuides, DlssInputs, DlssMode, NeuralInputs};
