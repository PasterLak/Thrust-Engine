use crate::types::BufferId;
use crate::vulkan::commands::Commands;
use crate::vulkan::device::Gpu;
use crate::vulkan::failed;
use crate::vulkan::host::{DeviceHost, HostImage, handle, pointer};
use crate::vulkan::resources::{color_layer, color_range};
use ash::vk::{self, Handle};
use std::ffi::c_void;
use thrust_core::{Error, Result};

pub struct StandIn {
    entry: ash::Entry,
    instance: Option<ash::Instance>,
    image: vk::Image,
}

impl StandIn {
    pub fn new() -> Result<Self> {
        Ok(Self {
            entry: unsafe { ash::Entry::load() }.map_err(Error::wrap("gpu.loader", "Vulkan loader"))?,
            instance: None,
            image: vk::Image::null(),
        })
    }

    pub fn create_layers(&mut self, gpu: &mut Gpu, size: [u32; 2]) -> Result<[HostImage; 2]> {
        let info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(vk::Format::R8G8B8A8_SRGB)
            .extent(vk::Extent3D {
                width: size[0],
                height: size[1],
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(2)
            .samples(vk::SampleCountFlags::TYPE_1)
            .usage(
                vk::ImageUsageFlags::TRANSFER_DST
                    | vk::ImageUsageFlags::TRANSFER_SRC
                    | vk::ImageUsageFlags::COLOR_ATTACHMENT,
            );
        self.release(gpu)?;
        let device = &gpu.context.device;
        self.image = unsafe { device.create_image(&info, None) }.map_err(failed("create layers"))?;
        let needs = unsafe { device.get_image_memory_requirements(self.image) };
        let local = vk::MemoryPropertyFlags::DEVICE_LOCAL;
        let slice = gpu.memory.allocate(&gpu.context, needs, local, false, false)?;
        unsafe {
            gpu.context
                .device
                .bind_image_memory(self.image, slice.memory, slice.offset)
        }
        .map_err(failed("bind layers"))?;
        Ok([0, 1].map(|layer| unsafe { HostImage::new(self.image.as_raw(), layer, size) }))
    }

    pub fn release(&mut self, gpu: &mut Gpu) -> Result<()> {
        gpu.wait_idle()?;
        unsafe { gpu.context.device.destroy_image(self.image, None) };
        self.image = vk::Image::null();
        Ok(())
    }

    fn instance(&self) -> Result<&ash::Instance> {
        self.instance
            .as_ref()
            .ok_or_else(|| Error::new("gpu.stand_in", "no instance was created"))
    }
}

unsafe impl DeviceHost for StandIn {
    unsafe fn create_instance(&mut self, _: *const c_void, info: *const c_void) -> Result<*const c_void> {
        let info = unsafe { &*info.cast::<vk::InstanceCreateInfo<'_>>() };
        let created = unsafe { self.entry.create_instance(info, None) }.map_err(failed("create instance"))?;
        Ok(pointer(self.instance.insert(created).handle()))
    }

    unsafe fn physical_device(&mut self, _: *const c_void) -> Result<*const c_void> {
        let instance = self.instance()?;
        let devices = unsafe { instance.enumerate_physical_devices() }.map_err(failed("list devices"))?;
        let discrete = devices.iter().find(|device| {
            let properties = unsafe { instance.get_physical_device_properties(**device) };
            properties.device_type == vk::PhysicalDeviceType::DISCRETE_GPU
        });
        discrete
            .or(devices.first())
            .map(|device| pointer(*device))
            .ok_or_else(|| Error::new("gpu.stand_in", "no GPU"))
    }

    unsafe fn create_device(
        &mut self,
        _: *const c_void,
        physical: *const c_void,
        info: *const c_void,
    ) -> Result<*const c_void> {
        let info = unsafe { &*info.cast::<vk::DeviceCreateInfo<'_>>() };
        let device = unsafe { self.instance()?.create_device(handle(physical), info, None) };
        Ok(pointer(device.map_err(failed("create device"))?.handle()))
    }
}

impl Commands<'_> {
    pub fn copy_layer_to_buffer(&mut self, source: &HostImage, buffer: BufferId) -> Result<()> {
        let target = self.gpu.buffer(buffer)?.raw;
        let [width, height] = source.size();
        let ready = vk::ImageLayout::TRANSFER_SRC_OPTIMAL;
        let barrier = [vk::ImageMemoryBarrier2::default()
            .src_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
            .src_access_mask(vk::AccessFlags2::MEMORY_WRITE)
            .dst_stage_mask(vk::PipelineStageFlags2::ALL_TRANSFER)
            .dst_access_mask(vk::AccessFlags2::TRANSFER_READ)
            .old_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .new_layout(ready)
            .image(source.raw)
            .subresource_range(vk::ImageSubresourceRange {
                base_array_layer: source.layer,
                ..color_range(0, 1)
            })];
        let region = [vk::BufferImageCopy::default()
            .image_subresource(vk::ImageSubresourceLayers {
                base_array_layer: source.layer,
                ..color_layer(0)
            })
            .image_extent(vk::Extent3D {
                width,
                height,
                depth: 1,
            })];
        let device = &self.gpu.context.device;
        unsafe {
            let info = vk::DependencyInfo::default().image_memory_barriers(&barrier);
            device.cmd_pipeline_barrier2(self.raw, &info);
            device.cmd_copy_image_to_buffer(self.raw, source.raw, ready, target, &region);
        }
        self.full_barrier();
        Ok(())
    }
}
