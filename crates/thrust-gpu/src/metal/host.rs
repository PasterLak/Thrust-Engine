use crate::metal::commands::Commands;
use crate::metal::device::Gpu;
use crate::types::{BufferId, GpuConfig, ImageId};
use std::ffi::c_void;
use thrust_core::{Error, Result};

#[allow(clippy::missing_safety_doc)]
pub unsafe trait DeviceHost {
    #[allow(clippy::missing_safety_doc)]
    unsafe fn create_instance(&mut self, loader: *const c_void, info: *const c_void)
    -> Result<*const c_void>;

    #[allow(clippy::missing_safety_doc)]
    unsafe fn physical_device(&mut self, instance: *const c_void) -> Result<*const c_void>;

    #[allow(clippy::missing_safety_doc)]
    unsafe fn create_device(
        &mut self,
        loader: *const c_void,
        physical: *const c_void,
        info: *const c_void,
    ) -> Result<*const c_void>;
}

#[derive(Clone, Copy, Debug)]
pub struct NativeDevice {
    pub instance: *const c_void,
    pub physical: *const c_void,
    pub device: *const c_void,
    pub family: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct HostImage {
    size: [u32; 2],
}

pub struct StandIn;

fn absent() -> Error {
    Error::new("gpu.host", "VR needs Vulkan, which this system does not have")
}

impl HostImage {
    #[allow(clippy::missing_safety_doc)]
    pub unsafe fn new(_: u64, _: u32, size: [u32; 2]) -> Self {
        Self { size }
    }

    pub fn size(&self) -> [u32; 2] {
        self.size
    }
}

impl Gpu {
    pub fn hosted(_: GpuConfig, _: &mut dyn DeviceHost) -> Result<Self> {
        Err(absent())
    }

    pub fn native(&self) -> NativeDevice {
        let none = std::ptr::null();
        NativeDevice {
            instance: none,
            physical: none,
            device: none,
            family: 0,
        }
    }
}

impl StandIn {
    pub fn new() -> Result<Self> {
        Err(absent())
    }

    pub fn create_layers(&mut self, _: &mut Gpu, _: [u32; 2]) -> Result<[HostImage; 2]> {
        Err(absent())
    }

    pub fn release(&mut self, _: &mut Gpu) -> Result<()> {
        Ok(())
    }
}

unsafe impl DeviceHost for StandIn {
    unsafe fn create_instance(&mut self, _: *const c_void, _: *const c_void) -> Result<*const c_void> {
        Err(absent())
    }

    unsafe fn physical_device(&mut self, _: *const c_void) -> Result<*const c_void> {
        Err(absent())
    }

    unsafe fn create_device(
        &mut self,
        _: *const c_void,
        _: *const c_void,
        _: *const c_void,
    ) -> Result<*const c_void> {
        Err(absent())
    }
}

impl Commands<'_> {
    pub fn copy_to_layer(&mut self, _: ImageId, _: &HostImage) -> Result<()> {
        Err(absent())
    }

    pub fn copy_layer_to_buffer(&mut self, _: &HostImage, _: BufferId) -> Result<()> {
        Err(absent())
    }
}
