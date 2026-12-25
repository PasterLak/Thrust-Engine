use crate::commands::Commands;
use crate::context::Context;
use crate::device::Gpu;
use crate::failed;
use crate::resources::{ImageId, color_range};
use ash::vk;
use thrust_core::{Error, Result};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UpscalerVendor {
    Dlss,
    Fsr,
    Xess,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UpscalerQuality {
    Native,
    Quality,
    Balanced,
    Performance,
}

pub struct UpscalerInputs {
    pub color: ImageId,
    pub depth: ImageId,
    pub motion: ImageId,
    pub output: ImageId,
    pub size: [u32; 2],
    pub jitter: [f32; 2],
    pub near: f32,
    pub vertical_fov: f32,
    pub milliseconds: f32,
    pub reset: bool,
}

pub(crate) trait Provider {
    fn vendor(&self) -> UpscalerVendor;
    fn version(&self) -> &str;
    fn configure(
        &mut self,
        context: &Context,
        quality: UpscalerQuality,
        output: [u32; 2],
    ) -> Result<[u32; 2]>;
    fn record(&self, gpu: &Gpu, commands: vk::CommandBuffer, inputs: &UpscalerInputs) -> Result<()>;
}

fn open(context: &Context, vendor: UpscalerVendor) -> Result<Box<dyn Provider>> {
    match vendor {
        UpscalerVendor::Dlss => Err(Error::new("gpu.upscaler", "DLSS has its own calls")),
        #[cfg(all(feature = "upscalers", windows))]
        UpscalerVendor::Fsr => Ok(Box::new(crate::fsr::Fsr::new(context)?)),
        #[cfg(all(feature = "upscalers", windows))]
        UpscalerVendor::Xess => Ok(Box::new(crate::xess::Xess::new(context)?)),
        #[cfg(not(all(feature = "upscalers", windows)))]
        _ => {
            let _ = context;
            Err(Error::new("gpu.upscaler", "built without the feature upscalers"))
        }
    }
}

impl Gpu {
    pub fn probe_upscaler(&self, vendor: UpscalerVendor) -> Result<String> {
        match &self.upscaler {
            Some(running) if running.vendor() == vendor => Ok(running.version().to_owned()),
            _ => Ok(open(&self.context, vendor)?.version().to_owned()),
        }
    }

    pub fn configure_upscaler(
        &mut self,
        vendor: UpscalerVendor,
        quality: UpscalerQuality,
        output: [u32; 2],
    ) -> Result<[u32; 2]> {
        self.wait_idle()?;
        let running = self.upscaler.take().filter(|running| running.vendor() == vendor);
        let mut provider = match running {
            Some(running) => running,
            None => open(&self.context, vendor)?,
        };
        let size = provider.configure(&self.context, quality, output)?;
        self.upscaler = Some(provider);
        Ok(size)
    }

    pub fn stop_upscaler(&mut self) -> Result<()> {
        if self.upscaler.is_some() {
            self.wait_idle()?;
            self.upscaler = None;
        }
        Ok(())
    }

    pub fn used_memory(&self) -> Result<Option<u64>> {
        let (instance, physical) = (&self.context.instance, self.context.physical);
        let known = unsafe { instance.enumerate_device_extension_properties(physical) }
            .map_err(failed("list device extensions"))?;
        let name = ash::ext::memory_budget::NAME;
        if !known
            .iter()
            .any(|found| found.extension_name_as_c_str() == Ok(name))
        {
            return Ok(None);
        }
        let mut budget = vk::PhysicalDeviceMemoryBudgetPropertiesEXT::default();
        let mut memory = vk::PhysicalDeviceMemoryProperties2::default().push_next(&mut budget);
        unsafe { instance.get_physical_device_memory_properties2(physical, &mut memory) };
        let heaps = memory.memory_properties;
        let used = (0..heaps.memory_heap_count as usize)
            .filter(|heap| {
                let flags = heaps.memory_heaps[*heap].flags;
                flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL)
            })
            .map(|heap| budget.heap_usage[heap])
            .sum();
        Ok(Some(used))
    }
}

impl Commands<'_> {
    pub fn upscale(&mut self, name: &'static str, inputs: &UpscalerInputs) -> Result<()> {
        let gpu = &*self.gpu;
        let Some(provider) = &gpu.upscaler else {
            return Err(Error::new("gpu.upscaler", "not configured"));
        };
        let sources = [inputs.color, inputs.depth, inputs.motion];
        let (general, readable) = (
            vk::ImageLayout::GENERAL,
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
        );
        self.convert(&sources, general, readable);
        let mut outcome = Ok(());
        self.timed(name, |_, raw| outcome = provider.record(gpu, raw, inputs));
        self.convert(&sources, readable, general);
        self.bind_resources();
        outcome
    }

    pub(crate) fn convert(&self, images: &[ImageId], from: vk::ImageLayout, to: vk::ImageLayout) {
        const MOST: usize = 7;
        let barriers: [_; MOST] = std::array::from_fn(|index| {
            let image = images[index % images.len()];
            vk::ImageMemoryBarrier2::default()
                .src_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                .src_access_mask(vk::AccessFlags2::MEMORY_WRITE)
                .dst_stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)
                .dst_access_mask(vk::AccessFlags2::MEMORY_READ | vk::AccessFlags2::MEMORY_WRITE)
                .old_layout(from)
                .new_layout(to)
                .image(self.gpu.images[image.0 as usize].raw)
                .subresource_range(color_range(0, 1))
        });
        let info = vk::DependencyInfo::default().image_memory_barriers(&barriers[..images.len()]);
        unsafe { self.gpu.context.device.cmd_pipeline_barrier2(self.raw, &info) };
    }
}
