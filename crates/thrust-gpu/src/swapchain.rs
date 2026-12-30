use crate::context::Context;
use crate::failed;
use crate::watch::locked;
use ash::{khr, vk};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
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
    pub raw: vk::SwapchainKHR,
    pub images: Vec<vk::Image>,
    pub rendered: Vec<vk::Semaphore>,
    pub extent: vk::Extent2D,
    gate: Mutex<()>,
    stale: AtomicBool,
}

#[derive(Clone, Copy)]
pub(crate) struct ChainDesc {
    pub size: [u32; 2],
    pub wide: bool,
    pub pacing: Pacing,
    pub vendor_latency: bool,
    pub generates: bool,
}

const RETRY: Duration = Duration::from_micros(200);
const GENERATING_IMAGES: u32 = 5;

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

fn fitting([width, height]: [u32; 2], caps: &vk::SurfaceCapabilitiesKHR) -> Option<vk::Extent2D> {
    let (least, most) = (caps.min_image_extent, caps.max_image_extent);
    let extent = vk::Extent2D {
        width: width.max(least.width).min(most.width),
        height: height.max(least.height).min(most.height),
    };
    (extent.width > 0 && extent.height > 0).then_some(extent)
}

impl Swapchain {
    pub fn new(context: &Context, desc: ChainDesc, old: Option<&Swapchain>) -> Result<Option<Self>> {
        let wide = desc.wide;
        let (surface, instance) = (context.surface, &context.surface_loader);
        let caps = unsafe { instance.get_physical_device_surface_capabilities(context.physical, surface) }
            .map_err(failed("surface capabilities"))?;
        let Some(extent) = fitting(desc.size, &caps) else {
            return Ok(None);
        };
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
        let mode = desc.pacing.mode(&modes);
        let maximum = if caps.max_image_count == 0 {
            u32::MAX
        } else {
            caps.max_image_count
        };
        let least = if desc.generates { GENERATING_IMAGES } else { 0 };
        let mut latency = vk::SwapchainLatencyCreateInfoNV::default().latency_mode_enable(true);
        let mut info = vk::SwapchainCreateInfoKHR::default()
            .surface(surface)
            .min_image_count((caps.min_image_count + 1).max(least).min(maximum))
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
        if desc.vendor_latency {
            info = info.push_next(&mut latency);
        }
        let loader = khr::swapchain::Device::new(&context.instance, &context.device);
        let raw = unsafe { loader.create_swapchain(&info, None) }.map_err(failed("create swapchain"))?;
        let mut chain = Self {
            loader,
            raw,
            images: Vec::new(),
            rendered: Vec::new(),
            extent,
            gate: Mutex::new(()),
            stale: AtomicBool::new(false),
        };
        match chain.add_images(context) {
            Ok(()) => Ok(Some(chain)),
            Err(error) => {
                chain.destroy(context);
                Err(error)
            }
        }
    }

    fn add_images(&mut self, context: &Context) -> Result<()> {
        self.images =
            unsafe { self.loader.get_swapchain_images(self.raw) }.map_err(failed("swapchain images"))?;
        let info = vk::SemaphoreCreateInfo::default();
        for _ in &self.images {
            let semaphore = unsafe { context.device.create_semaphore(&info, None) }
                .map_err(failed("create semaphore"))?;
            self.rendered.push(semaphore);
        }
        Ok(())
    }

    pub fn acquire(&self, signal: vk::Semaphore, shared: bool) -> Result<Option<u32>> {
        let patience = if shared { 0 } else { u64::MAX };
        loop {
            let gate = locked(&self.gate);
            let fence = vk::Fence::null();
            let outcome = unsafe { self.loader.acquire_next_image(self.raw, patience, signal, fence) };
            drop(gate);
            match outcome {
                Ok((index, _)) => return Ok(Some(index)),
                Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => return Ok(None),
                Err(vk::Result::NOT_READY | vk::Result::TIMEOUT) => std::thread::sleep(RETRY),
                Err(error) => return Err(failed("acquire image")(error)),
            }
        }
    }

    pub fn is_stale(&self) -> bool {
        self.stale.load(Ordering::Relaxed)
    }

    pub fn present(&self, queue: vk::Queue, index: u32, id: Option<u64>) -> Result<()> {
        let (waits, chains, indices) = ([self.rendered[index as usize]], [self.raw], [index]);
        let ids = [id.unwrap_or(0)];
        let mut named = vk::PresentIdKHR::default().present_ids(&ids);
        let mut info = vk::PresentInfoKHR::default()
            .wait_semaphores(&waits)
            .swapchains(&chains)
            .image_indices(&indices);
        if id.is_some() {
            info = info.push_next(&mut named);
        }
        let gate = locked(&self.gate);
        let outcome = unsafe { self.loader.queue_present(queue, &info) };
        drop(gate);
        match outcome {
            Ok(false) => Ok(()),
            Ok(true) | Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                self.stale.store(true, Ordering::Relaxed);
                Ok(())
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_minimized_window_gets_no_swapchain() {
        let caps = |least, most| {
            let [min_image_extent, max_image_extent] = [least, most].map(|side| vk::Extent2D {
                width: side,
                height: side,
            });
            vk::SurfaceCapabilitiesKHR {
                min_image_extent,
                max_image_extent,
                ..Default::default()
            }
        };
        let sides = |extent: Option<vk::Extent2D>| extent.map(|extent| [extent.width, extent.height]);
        assert_eq!(sides(fitting([800, 600], &caps(0, 0))), None);
        assert_eq!(sides(fitting([0, 600], &caps(0, 4096))), None);
        assert_eq!(sides(fitting([800, 6000], &caps(1, 4096))), Some([800, 4096]));
    }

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
