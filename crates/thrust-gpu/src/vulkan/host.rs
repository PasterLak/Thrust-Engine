use crate::types::{Format, GpuConfig, ImageId};
use crate::vulkan::commands::Commands;
use crate::vulkan::context::Context;
use crate::vulkan::device::Gpu;
use crate::vulkan::resources::{color_layer, color_range};
use ash::vk::{self, Handle};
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
    pub(crate) raw: vk::Image,
    pub(crate) layer: u32,
    size: [u32; 2],
}

impl HostImage {
    #[allow(clippy::missing_safety_doc)]
    pub unsafe fn new(raw: u64, layer: u32, size: [u32; 2]) -> Self {
        Self {
            raw: vk::Image::from_raw(raw),
            layer,
            size,
        }
    }

    pub fn size(&self) -> [u32; 2] {
        self.size
    }
}

pub(crate) fn pointer(handle: impl Handle) -> *const c_void {
    handle.as_raw() as *const c_void
}

pub(crate) fn handle<H: Handle>(pointer: *const c_void) -> H {
    H::from_raw(pointer as u64)
}

pub(crate) fn loader(entry: &ash::Entry) -> *const c_void {
    entry.static_fn().get_instance_proc_addr as *const c_void
}

impl Gpu {
    pub fn hosted(config: GpuConfig, host: &mut dyn DeviceHost) -> Result<Self> {
        Self::on(Context::hosted(config.validation, host)?)
    }

    pub fn native(&self) -> NativeDevice {
        NativeDevice {
            instance: pointer(self.context.instance.handle()),
            physical: pointer(self.context.physical),
            device: pointer(self.context.device.handle()),
            family: self.context.family,
        }
    }
}

impl Commands<'_> {
    pub fn copy_to_layer(&mut self, source: ImageId, target: &HostImage) -> Result<()> {
        let image = &self.gpu.images[source.0 as usize];
        let size = [image.desc.width, image.desc.height];
        if size != target.size || image.desc.format != Format::Rgba8Unorm {
            return Err(Error::new(
                "gpu.host_image",
                format!("{size:?} does not fit an image of {:?}", target.size),
            ));
        }
        self.full_barrier();
        let device = &self.gpu.context.device;
        let whole = vk::ImageSubresourceRange {
            base_array_layer: target.layer,
            ..color_range(0, 1)
        };
        let barrier = vk::ImageMemoryBarrier2::default()
            .image(target.raw)
            .subresource_range(whole);
        let ready = vk::ImageLayout::TRANSFER_DST_OPTIMAL;
        let before = [barrier
            .src_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
            .dst_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
            .dst_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
            .old_layout(vk::ImageLayout::UNDEFINED)
            .new_layout(ready)];
        let after = [barrier
            .src_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
            .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
            .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
            .old_layout(ready)
            .new_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];
        let region = [vk::ImageCopy::default()
            .src_subresource(color_layer(0))
            .dst_subresource(vk::ImageSubresourceLayers {
                base_array_layer: target.layer,
                ..color_layer(0)
            })
            .extent(vk::Extent3D {
                width: size[0],
                height: size[1],
                depth: 1,
            })];
        let general = vk::ImageLayout::GENERAL;
        unsafe {
            let info = vk::DependencyInfo::default().image_memory_barriers(&before);
            device.cmd_pipeline_barrier2(self.raw, &info);
            device.cmd_copy_image(self.raw, image.raw, general, target.raw, ready, &region);
            let info = vk::DependencyInfo::default().image_memory_barriers(&after);
            device.cmd_pipeline_barrier2(self.raw, &info);
        }
        Ok(())
    }
}
