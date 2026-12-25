use crate::context::Context;
use crate::failed;
use ash::{khr, vk};
use thrust_core::{Error, Result};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Pacing {
    #[default]
    Latest,
    Steady,
    Immediate,
}

impl Pacing {
    fn mode(self, offered: &[vk::PresentModeKHR]) -> vk::PresentModeKHR {
        let wanted: &[vk::PresentModeKHR] = match self {
            Self::Latest => &[vk::PresentModeKHR::MAILBOX],
            Self::Steady => &[],
            Self::Immediate => &[vk::PresentModeKHR::IMMEDIATE, vk::PresentModeKHR::MAILBOX],
        };
        let found = wanted.iter().find(|mode| offered.contains(mode));
        found.copied().unwrap_or(vk::PresentModeKHR::FIFO)
    }
}

pub(crate) struct Swapchain {
    loader: khr::swapchain::Device,
    raw: vk::SwapchainKHR,
    pub images: Vec<vk::Image>,
    pub rendered: Vec<vk::Semaphore>,
    pub extent: vk::Extent2D,
    window: [u32; 2],
    stretched: bool,
}

fn surface_formats(context: &Context) -> Result<Vec<vk::SurfaceFormatKHR>> {
    unsafe {
        context
            .surface_loader
            .get_physical_device_surface_formats(context.physical, context.surface)
    }
    .map_err(failed("surface formats"))
}

pub(crate) fn wide_range_format(context: &Context) -> Result<Option<vk::SurfaceFormatKHR>> {
    if context.surface == vk::SurfaceKHR::null() {
        return Ok(None);
    }
    Ok(surface_formats(context)?.into_iter().find(|format| {
        format.format == vk::Format::R16G16B16A16_SFLOAT
            && format.color_space == vk::ColorSpaceKHR::EXTENDED_SRGB_LINEAR_EXT
    }))
}

impl Swapchain {
    pub fn new(
        context: &Context,
        [window, picture]: [[u32; 2]; 2],
        old: Option<&Swapchain>,
        wide: bool,
        pacing: Pacing,
    ) -> Result<Self> {
        let (surface, instance) = (context.surface, &context.surface_loader);
        let caps = unsafe { instance.get_physical_device_surface_capabilities(context.physical, surface) }
            .map_err(failed("surface capabilities"))?;
        let wide = if wide { wide_range_format(context)? } else { None };
        let formats = surface_formats(context)?;
        let modes = unsafe { instance.get_physical_device_surface_present_modes(context.physical, surface) }
            .map_err(failed("present modes"))?;
        let plain = formats.iter().copied().find(|format| {
            matches!(
                format.format,
                vk::Format::B8G8R8A8_UNORM | vk::Format::R8G8B8A8_UNORM
            )
        });
        let format = wide
            .or(plain)
            .ok_or_else(|| Error::new("gpu.surface_format", "no 8-bit surface format"))?;
        let mode = pacing.mode(&modes);
        let stretched = can_stretch(context, mode, picture)?;
        let [width, height] = picture;
        let extent = if stretched {
            vk::Extent2D { width, height }
        } else {
            vk::Extent2D {
                width: window[0].clamp(caps.min_image_extent.width, caps.max_image_extent.width),
                height: window[1].clamp(caps.min_image_extent.height, caps.max_image_extent.height),
            }
        };
        let maximum = if caps.max_image_count == 0 {
            u32::MAX
        } else {
            caps.max_image_count
        };
        let mut flip = vk::SurfaceFullScreenExclusiveInfoEXT::default()
            .full_screen_exclusive(vk::FullScreenExclusiveEXT::ALLOWED);
        let mut info = vk::SwapchainCreateInfoKHR::default()
            .surface(surface)
            .min_image_count((caps.min_image_count + 1).min(maximum))
            .image_format(format.format)
            .image_color_space(format.color_space)
            .image_extent(extent)
            .image_array_layers(1)
            .image_usage(vk::ImageUsageFlags::TRANSFER_DST)
            .pre_transform(caps.current_transform)
            .composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE)
            .present_mode(mode)
            .clipped(true)
            .old_swapchain(old.map_or(vk::SwapchainKHR::null(), |old| old.raw));
        let mut stretch = vk::SwapchainPresentScalingCreateInfoEXT::default()
            .scaling_behavior(vk::PresentScalingFlagsEXT::STRETCH);
        if stretched {
            info = info.push_next(&mut stretch);
        }
        if context.direct_flip {
            info = info.push_next(&mut flip);
        }
        let loader = khr::swapchain::Device::new(&context.instance, &context.device);
        let raw = unsafe { loader.create_swapchain(&info, None) }.map_err(failed("create swapchain"))?;
        let images = unsafe { loader.get_swapchain_images(raw) }.map_err(failed("swapchain images"))?;
        let rendered = images
            .iter()
            .map(|_| unsafe {
                context
                    .device
                    .create_semaphore(&vk::SemaphoreCreateInfo::default(), None)
            })
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(failed("create semaphore"))?;
        Ok(Self {
            loader,
            raw,
            images,
            rendered,
            extent,
            window,
            stretched,
        })
    }

    pub fn sizes(&self) -> ([u32; 2], [u32; 2]) {
        (self.window, [self.extent.width, self.extent.height])
    }

    pub fn fits(&self, window: [u32; 2], picture: [u32; 2]) -> bool {
        let drawn = [self.extent.width, self.extent.height];
        self.window == window && (!self.stretched || drawn == picture)
    }

    pub fn acquire(&self, signal: vk::Semaphore) -> Result<Option<u32>> {
        match unsafe {
            self.loader
                .acquire_next_image(self.raw, u64::MAX, signal, vk::Fence::null())
        } {
            Ok((index, _)) => Ok(Some(index)),
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => Ok(None),
            Err(error) => Err(failed("acquire image")(error)),
        }
    }

    pub fn present(&self, queue: vk::Queue, index: u32) -> Result<bool> {
        let (waits, chains, indices) = ([self.rendered[index as usize]], [self.raw], [index]);
        let info = vk::PresentInfoKHR::default()
            .wait_semaphores(&waits)
            .swapchains(&chains)
            .image_indices(&indices);
        match unsafe { self.loader.queue_present(queue, &info) } {
            Ok(suboptimal) => Ok(!suboptimal || self.stretched),
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => Ok(false),
            Err(error) => Err(failed("present")(error)),
        }
    }

    pub fn destroy(&self, context: &Context) {
        unsafe {
            for semaphore in &self.rendered {
                context.device.destroy_semaphore(*semaphore, None);
            }
            self.loader.destroy_swapchain(self.raw, None);
        }
    }
}

fn can_stretch(context: &Context, mode: vk::PresentModeKHR, picture: [u32; 2]) -> Result<bool> {
    if !context.stretches {
        return Ok(false);
    }
    let loader = khr::get_surface_capabilities2::Instance::new(&context.entry, &context.instance);
    let mut mode = vk::SurfacePresentModeEXT::default().present_mode(mode);
    let info = vk::PhysicalDeviceSurfaceInfo2KHR::default()
        .surface(context.surface)
        .push_next(&mut mode);
    let mut scaling = vk::SurfacePresentScalingCapabilitiesEXT::default();
    let mut caps = vk::SurfaceCapabilities2KHR::default().push_next(&mut scaling);
    unsafe { loader.get_physical_device_surface_capabilities2(context.physical, &info, &mut caps) }
        .map_err(failed("surface scaling"))?;
    let (low, high) = (scaling.min_scaled_image_extent, scaling.max_scaled_image_extent);
    Ok(scaling
        .supported_present_scaling
        .contains(vk::PresentScalingFlagsEXT::STRETCH)
        && (low.width..=high.width).contains(&picture[0])
        && (low.height..=high.height).contains(&picture[1]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pacing_falls_back_to_the_mode_that_always_exists() {
        let (fifo, mailbox) = (vk::PresentModeKHR::FIFO, vk::PresentModeKHR::MAILBOX);
        let all = [fifo, mailbox, vk::PresentModeKHR::IMMEDIATE];
        assert_eq!(Pacing::Latest.mode(&all), mailbox);
        assert_eq!(Pacing::Steady.mode(&all), fifo);
        assert_eq!(Pacing::Immediate.mode(&all), all[2]);
        assert_eq!(Pacing::Immediate.mode(&all[..2]), mailbox);
        assert_eq!(Pacing::Latest.mode(&all[..1]), fifo);
    }
}
