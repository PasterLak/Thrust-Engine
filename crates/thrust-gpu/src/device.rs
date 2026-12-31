use crate::accel::{Accel, Refit};
use crate::context::{Context, SharedWindow, Wish, validation_messages};
use crate::failed;
use crate::foundation::{FrameSlot, SAMPLERS};
use crate::launch::{LaunchKind, Launched};
use crate::memory::{Memory, Slice};
use crate::pipeline_cache::KeptPipelines;
use crate::pipelines::PipelineWork;
use crate::pool::Pool;
use crate::present::Pacer;
use crate::progress::PipelineProgress;
use crate::resources::{Buffer, BufferId, BufferKind, Image, ImageDesc, ImageId};
use crate::scope::Scopes;
use crate::streaming::StreamPool;
use crate::swapchain::Swapchain;
use ash::vk;
use std::sync::Arc;
use thrust_core::{Error, Result};

pub(crate) const MAX_IMAGES: u32 = 2048;
pub(crate) const PUSH_BYTES: u32 = 72;
pub(crate) const MAX_PASSES: u32 = 64;
pub(crate) const FRAMES: usize = 2;

pub struct GpuConfig {
    pub validation: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct GpuCaps<'a> {
    pub name: &'a str,
    pub mesh_shaders: bool,
    pub rays: bool,
    pub launches: Option<LaunchKind>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PipelineId(pub(crate) u32);

pub struct Gpu {
    pub(crate) buffers: Vec<Option<Buffer>>,
    pub(crate) images: Vec<Image>,
    pub(crate) free_buffers: Vec<BufferId>,
    pub(crate) retired_buffers: Vec<(Buffer, u32)>,
    pub(crate) pipelines: Vec<vk::Pipeline>,
    pub(crate) work: PipelineWork,
    pub(crate) accels: Vec<Option<(Accel, Option<Refit>)>>,
    pub(crate) scopes: Scopes,
    pub(crate) tlas: Option<(Accel, Refit)>,
    pub(crate) upscaler: Option<Box<dyn crate::upscaler::Provider>>,
    #[cfg(all(feature = "dlss", windows))]
    pub(crate) dlss: Option<crate::dlss::Dlss>,
    #[cfg(all(feature = "dlss", windows))]
    pub(crate) neural: Option<crate::neural::Neural>,
    pub(crate) launched: Vec<Launched>,
    pub(crate) frames: Vec<FrameSlot>,
    pub(crate) frame: usize,
    pub(crate) pages_bound: bool,
    pub(crate) swapchain: Option<Arc<Swapchain>>,
    pub(crate) pacer: Pacer,
    pub(crate) wide_range: bool,
    pub(crate) layout: vk::PipelineLayout,
    pub(crate) set: vk::DescriptorSet,
    pub(crate) set_layout: vk::DescriptorSetLayout,
    pub(crate) descriptor_pool: vk::DescriptorPool,
    pub(crate) samplers: [vk::Sampler; SAMPLERS],
    pub(crate) transfer_pool: vk::CommandPool,
    pub(crate) memory: Memory,
    pub(crate) stream: StreamPool,
    pub(crate) pool: Option<Pool>,
    pub(crate) heaps: Vec<Option<Slice>>,
    pub(crate) kept: Arc<KeptPipelines>,
    pub(crate) progress: Arc<PipelineProgress>,
    pub(crate) context: Context,
}

unsafe impl Send for Gpu {}

impl Gpu {
    pub fn new<W: SharedWindow>(config: GpuConfig, window: Option<&W>) -> Result<Self> {
        Self::on(Context::new(window, config.validation, Wish::ALL)?)
    }

    pub fn without_rays<W: SharedWindow>(config: GpuConfig, window: Option<&W>) -> Result<Self> {
        Self::on(Context::new(
            window,
            config.validation,
            Wish {
                rays: false,
                ..Wish::ALL
            },
        )?)
    }

    pub fn without_mesh_shaders<W: SharedWindow>(config: GpuConfig, window: Option<&W>) -> Result<Self> {
        Self::on(Context::new(
            window,
            config.validation,
            Wish {
                meshes: false,
                ..Wish::ALL
            },
        )?)
    }

    pub fn with_launches<W: SharedWindow>(config: GpuConfig, window: Option<&W>) -> Result<Self> {
        Self::on(Context::new(
            window,
            config.validation,
            Wish {
                launches: true,
                ..Wish::ALL
            },
        )?)
    }

    pub(crate) fn on(context: Context) -> Result<Self> {
        let mut gpu = Self {
            buffers: Vec::new(),
            images: Vec::new(),
            free_buffers: Vec::new(),
            retired_buffers: Vec::new(),
            pipelines: Vec::new(),
            work: PipelineWork::default(),
            launched: Vec::new(),
            accels: Vec::new(),
            scopes: Scopes::default(),
            tlas: None,
            upscaler: None,
            #[cfg(all(feature = "dlss", windows))]
            dlss: None,
            #[cfg(all(feature = "dlss", windows))]
            neural: None,
            frames: Vec::with_capacity(FRAMES),
            frame: 0,
            pages_bound: false,
            swapchain: None,
            pacer: Pacer::default(),
            wide_range: false,
            layout: vk::PipelineLayout::null(),
            set: vk::DescriptorSet::null(),
            set_layout: vk::DescriptorSetLayout::null(),
            descriptor_pool: vk::DescriptorPool::null(),
            samplers: [vk::Sampler::null(); SAMPLERS],
            transfer_pool: vk::CommandPool::null(),
            memory: Memory::new(&context),
            stream: StreamPool::default(),
            pool: None,
            heaps: Vec::new(),
            kept: Arc::new(KeptPipelines::none(&context.device)),
            progress: Arc::default(),
            context,
        };
        gpu.lay_foundation()?;
        Ok(gpu)
    }

    pub fn caps(&self) -> GpuCaps<'_> {
        GpuCaps {
            name: &self.context.name,
            mesh_shaders: self.context.mesh.is_some(),
            rays: self.context.rays,
            launches: self.context.launch.as_ref().map(|launch| launch.kind),
        }
    }

    pub fn pipeline_progress(&self) -> Arc<PipelineProgress> {
        self.progress.clone()
    }

    pub fn reserved_memory(&self) -> u64 {
        self.memory.reserved_bytes()
    }

    pub fn validation_messages(&self) -> u32 {
        validation_messages()
    }

    pub fn create_buffer(&mut self, size: u64, kind: BufferKind) -> Result<BufferId> {
        let made = Buffer::new(&self.context, &mut self.memory, size, kind);
        let buffer = match made {
            Err(_) if !self.retired_buffers.is_empty() => {
                self.wait_idle()?;
                self.flush_retired();
                Buffer::new(&self.context, &mut self.memory, size, kind)?
            }
            made => made?,
        };
        let id = self.free_buffers.pop().unwrap_or_else(|| {
            self.buffers.push(None);
            BufferId(self.buffers.len() as u32 - 1)
        });
        self.buffers[id.0 as usize] = Some(buffer);
        self.scopes.note_buffer(id);
        Ok(id)
    }

    pub(crate) fn buffer(&self, id: BufferId) -> Result<&Buffer> {
        self.buffers
            .get(id.0 as usize)
            .and_then(Option::as_ref)
            .ok_or_else(|| Error::new("gpu.stale_buffer", format!("{id:?}")))
    }

    pub fn address(&self, id: BufferId) -> Result<u64> {
        Ok(self.buffer(id)?.address)
    }

    pub fn write(&mut self, id: BufferId, offset: u64, bytes: &[u8]) -> Result<()> {
        let buffer = self.buffer(id)?;
        if buffer.slice.mapped.is_null() || offset + bytes.len() as u64 > buffer.size {
            return Err(Error::new(
                "gpu.write",
                "buffer is not writable or the range is out of bounds",
            ));
        }
        unsafe {
            let target = buffer.slice.mapped.add(offset as usize);
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
        }
        Ok(())
    }

    pub fn read(&self, id: BufferId, bytes: usize) -> Result<Vec<u8>> {
        let buffer = self.buffer(id)?;
        if buffer.slice.mapped.is_null() || bytes as u64 > buffer.size {
            return Err(Error::new(
                "gpu.read",
                "buffer is not readable or the range is out of bounds",
            ));
        }
        self.wait_idle()?;
        Ok(unsafe { std::slice::from_raw_parts(buffer.slice.mapped, bytes) }.to_vec())
    }

    pub fn release_buffer(&mut self, id: BufferId) -> Result<()> {
        if let Some(buffer) = self.buffers[id.0 as usize].take() {
            self.retired_buffers.push((buffer, FRAMES as u32));
        }
        Ok(())
    }

    pub fn create_image(&mut self, desc: ImageDesc) -> Result<ImageId> {
        let image = Image::new(&self.context, &mut self.memory, desc)?;
        let image = self.initialized(image)?;
        self.add_scoped_image(image)
    }

    pub fn create_target(&mut self, desc: ImageDesc) -> Result<ImageId> {
        let image = Image::target(&self.context, &mut self.memory, desc)?;
        let image = self.initialized(image)?;
        self.add_scoped_image(image)
    }

    pub fn resize_target(&mut self, id: ImageId, [width, height]: [u32; 2]) -> Result<()> {
        self.wait_idle()?;
        let desc = ImageDesc {
            width,
            height,
            ..self.images[id.0 as usize].desc
        };
        let old = std::mem::replace(&mut self.images[id.0 as usize], Image::vacant(desc));
        old.destroy(&self.context);
        if let Some(slice) = old.owned {
            self.memory.release(&self.context, slice);
        }
        let image = Image::target(&self.context, &mut self.memory, desc)?;
        let image = self.initialized(image)?;
        self.add_image(image, Some(id)).map(|_| ())
    }

    fn initialized(&mut self, image: Image) -> Result<Image> {
        match self.initialize_layout(image.raw, image.whole()) {
            Ok(()) => Ok(image),
            Err(error) => {
                self.discard_image(&image);
                Err(error)
            }
        }
    }

    pub(crate) fn discard_image(&mut self, image: &Image) {
        image.destroy(&self.context);
        if let Some(slice) = image.owned {
            self.memory.release(&self.context, slice);
        }
        if let Some(slice) = image.streamed {
            self.stream.give(&self.context, &mut self.memory, slice);
        }
    }

    pub(crate) fn add_scoped_image(&mut self, image: Image) -> Result<ImageId> {
        let slot = self.stream.vacant_slot();
        let id = self.add_image(image, slot)?;
        self.scopes.note_image(id);
        Ok(id)
    }

    pub(crate) fn add_image(&mut self, image: Image, slot: Option<ImageId>) -> Result<ImageId> {
        let next = ImageId(self.images.len() as u32);
        let id = slot.unwrap_or(next);
        if id.0 >= MAX_IMAGES {
            self.discard_image(&image);
            return Err(Error::new(
                "gpu.image_limit",
                format!("more than {MAX_IMAGES} images"),
            ));
        }
        if image.view != vk::ImageView::null() {
            self.bind_image(id, &image);
        }
        match self.images.get_mut(id.0 as usize) {
            Some(place) => *place = image,
            None => self.images.push(image),
        }
        Ok(id)
    }

    fn bind_image(&self, id: ImageId, image: &Image) {
        let info = |view| {
            [vk::DescriptorImageInfo::default()
                .image_view(view)
                .image_layout(vk::ImageLayout::GENERAL)]
        };
        let sampled = info(image.view);
        let storage = info(image.storage_view);
        let write = |binding, kind| {
            vk::WriteDescriptorSet::default()
                .dst_set(self.set)
                .dst_binding(binding)
                .dst_array_element(id.0)
                .descriptor_type(kind)
        };
        let writes = [
            write(0, vk::DescriptorType::SAMPLED_IMAGE).image_info(&sampled),
            write(1, vk::DescriptorType::STORAGE_IMAGE).image_info(&storage),
        ];
        let count = 1 + usize::from(image.storage_view != vk::ImageView::null());
        unsafe { self.context.device.update_descriptor_sets(&writes[..count], &[]) };
    }

    pub fn wait_idle(&self) -> Result<()> {
        self.pacer.drain();
        unsafe { self.context.device.device_wait_idle() }.map_err(failed("wait idle"))
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        let _ = self.wait_idle();
        let _ = self.close_pool();
        self.upscaler = None;
        #[cfg(all(feature = "dlss", windows))]
        if let Some(neural) = self.neural.take() {
            neural.destroy(self);
        }
        #[cfg(all(feature = "dlss", windows))]
        if let Some(dlss) = self.dlss.take() {
            dlss.destroy(&self.context);
        }
        self.pacer.close(&self.context);
        if let Some(swapchain) = self.swapchain.take() {
            swapchain.destroy(&self.context);
        }
        let tlas = self.tlas.take().map(|(accel, rebuild)| (accel, Some(rebuild)));
        for (accel, refit) in self.accels.drain(..).flatten().chain(tlas) {
            accel.destroy(&self.context, &mut self.memory);
            if let Some(refit) = refit {
                refit.destroy(&self.context, &mut self.memory);
            }
        }
        let retired = self.retired_buffers.drain(..).map(|(buffer, _)| buffer);
        for buffer in self.buffers.drain(..).flatten().chain(retired) {
            buffer.destroy(&self.context, &mut self.memory);
        }
        for image in self.images.drain(..) {
            image.destroy(&self.context);
        }
        self.work.destroy(&self.context.device);
        let device = &self.context.device;
        unsafe {
            for pipeline in &self.pipelines {
                device.destroy_pipeline(*pipeline, None);
            }
            for frame in &self.frames {
                frame.destroy(device);
            }
            device.destroy_command_pool(self.transfer_pool, None);
            device.destroy_pipeline_cache(self.kept.raw, None);
            device.destroy_pipeline_layout(self.layout, None);
            device.destroy_descriptor_pool(self.descriptor_pool, None);
            device.destroy_descriptor_set_layout(self.set_layout, None);
            for sampler in self.samplers {
                device.destroy_sampler(sampler, None);
            }
        }
        self.memory.destroy(&self.context);
    }
}
