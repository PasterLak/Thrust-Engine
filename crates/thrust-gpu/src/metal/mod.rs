mod accel;
mod accel_batch;
mod archive;
mod commands;
mod device;
mod heap;
mod host;
mod images;
mod pipeline;
mod raster;
mod recorder;
mod residency;
mod screen;
mod shapes;
mod streaming;
mod timing;
mod upload;

pub use commands::Commands;
pub use device::Gpu;
pub use host::{DeviceHost, HostImage, NativeDevice, StandIn};
pub use screen::SharedWindow;
pub(crate) use shapes::{ShapePlan, Structure};
pub use upload::Uploader;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSError;
use objc2_metal::{
    MTLAccelerationStructure, MTLBuffer, MTLCommandBuffer, MTLDevice, MTLHeap, MTLResourceOptions, MTLTexture,
};
use thrust_core::Error;

pub(crate) type RawBuffer = Retained<ProtocolObject<dyn MTLBuffer>>;
pub(crate) type RawCommands = Retained<ProtocolObject<dyn MTLCommandBuffer>>;
pub(crate) type RawDevice = Retained<ProtocolObject<dyn MTLDevice>>;
pub(crate) type RawHeap = Retained<ProtocolObject<dyn MTLHeap>>;
pub(crate) type RawShape = Retained<ProtocolObject<dyn MTLAccelerationStructure>>;
pub(crate) type RawTexture = Retained<ProtocolObject<dyn MTLTexture>>;

pub(crate) const PRIVATE: MTLResourceOptions =
    MTLResourceOptions::StorageModePrivate.union(MTLResourceOptions::HazardTrackingModeUntracked);
pub(crate) const SHARED: MTLResourceOptions =
    MTLResourceOptions::StorageModeShared.union(MTLResourceOptions::HazardTrackingModeUntracked);

pub(crate) fn missing(what: &'static str) -> impl FnOnce() -> Error {
    move || Error::new("gpu.metal", format!("could not create {what}"))
}

pub(crate) fn failed(what: &'static str) -> impl FnOnce(Retained<NSError>) -> Error {
    move |error| Error::new("gpu.metal", format!("{what}: {}", error.localizedDescription()))
}
