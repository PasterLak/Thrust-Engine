use crate::accel::{Accel, Refit};
use crate::context::{Context, SharedWindow, validation_messages};
use crate::failed;
use crate::memory::{Memory, Slice};
use crate::pool::Pool;
use crate::progress::PipelineProgress;
use crate::resources::{Buffer, BufferId, BufferKind, Image, ImageDesc, ImageId};
use crate::scope::Scopes;
use crate::streaming::StreamPool;
use crate::swapchain::Swapchain;
use ash::vk;
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;
use thrust_core::{Error, Result, parallel};

pub(crate) const MAX_IMAGES: u32 = 2048;
pub(crate) const PUSH_BYTES: u32 = 72;
pub(crate) const MAX_PASSES: u32 = 64;
pub(crate) const FRAMES: usize = 2;
const BINDINGS: usize = 4;
const ANISOTROPIES: [f32; 4] = [2.0, 4.0, 8.0, 16.0];
const SAMPLERS: usize = 3 + ANISOTROPIES.len();

pub struct GpuConfig {
    pub validation: bool,
}

#[derive(Clone, Debug)]
pub struct GpuCaps {
    pub name: String,
    pub mesh_shaders: bool,
    pub rays: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PipelineId(pub(crate) u32);

pub(crate) struct FrameSlot {
    pub pool: vk::CommandPool,
    pub commands: vk::CommandBuffer,
    pub fence: vk::Fence,
    pub acquired: vk::Semaphore,
    pub queries: vk::QueryPool,
    pub passes: RefCell<Vec<&'static str>>,
}

pub struct Gpu {
    pub(crate) buffers: Vec<Option<Buffer>>,
    pub(crate) images: Vec<Image>,
    pub(crate) pipelines: Vec<vk::Pipeline>,
    pub(crate) accels: Vec<Option<(Accel, Option<Refit>)>>,
    pub(crate) scopes: Scopes,
    pub(crate) tlas: Option<(Accel, Refit)>,
    #[cfg(all(feature = "dlss", windows))]
    pub(crate) dlss: Option<crate::dlss::Dlss>,
    #[cfg(all(feature = "dlss", windows))]
    pub(crate) neural: Option<crate::neural::Neural>,
    pub(crate) frames: Vec<FrameSlot>,
    pub(crate) frame: usize,
    pub(crate) swapchain: Option<Swapchain>,
    pub(crate) wide_range: bool,
    pub(crate) layout: vk::PipelineLayout,
    pub(crate) set: vk::DescriptorSet,
    set_layout: vk::DescriptorSetLayout,
    descriptor_pool: vk::DescriptorPool,
    samplers: [vk::Sampler; SAMPLERS],
    pub(crate) transfer_pool: vk::CommandPool,
    pub(crate) memory: Memory,
    pub(crate) stream: StreamPool,
    pub(crate) pool: Option<Pool>,
    pub(crate) heaps: Vec<Option<Slice>>,
    pub(crate) pipeline_cache: vk::PipelineCache,
    pub(crate) saved_cache: usize,
    pub(crate) cache_file: Option<PathBuf>,
    pub(crate) progress: Arc<PipelineProgress>,
    pub(crate) context: Context,
}

unsafe impl Send for Gpu {}

impl Gpu {
    pub fn new<W: SharedWindow>(config: GpuConfig, window: Option<&W>) -> Result<Self> {
        Self::on(Context::new(window, config.validation, true)?)
    }

    pub fn without_rays<W: SharedWindow>(config: GpuConfig, window: Option<&W>) -> Result<Self> {
        Self::on(Context::new(window, config.validation, false)?)
    }

    pub(crate) fn on(context: Context) -> Result<Self> {
        let device = &context.device;
        let repeat = vk::SamplerAddressMode::REPEAT;
        let mut samplers = [vk::Sampler::null(); SAMPLERS];
        samplers[0] = create_sampler(&context, repeat, 1.0)?;
        samplers[1] = create_sampler(&context, vk::SamplerAddressMode::CLAMP_TO_EDGE, 1.0)?;
        for (sampler, anisotropy) in samplers[2..].iter_mut().zip(ANISOTROPIES) {
            *sampler = create_sampler(&context, repeat, anisotropy)?;
        }
        samplers[SAMPLERS - 1] = create_shadow_sampler(&context)?;
        let set_layout = create_set_layout(&context, &samplers)?;
        let (descriptor_pool, set) = create_set(device, set_layout, context.rays)?;
        let push = [vk::PushConstantRange::default()
            .stage_flags(context.shader_stages())
            .size(PUSH_BYTES)];
        let set_layouts = [set_layout];
        let layout_info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&set_layouts)
            .push_constant_ranges(&push);
        let layout = unsafe { device.create_pipeline_layout(&layout_info, None) }
            .map_err(failed("create pipeline layout"))?;
        let frames = (0..FRAMES)
            .map(|_| create_frame(&context))
            .collect::<Result<Vec<_>>>()?;
        let transfer_pool = create_pool(&context)?;
        Ok(Self {
            buffers: Vec::new(),
            images: Vec::new(),
            pipelines: Vec::new(),
            accels: Vec::new(),
            scopes: Scopes::default(),
            tlas: None,
            #[cfg(all(feature = "dlss", windows))]
            dlss: None,
            #[cfg(all(feature = "dlss", windows))]
            neural: None,
            frames,
            frame: 0,
            swapchain: None,
            wide_range: false,
            layout,
            set,
            set_layout,
            descriptor_pool,
            samplers,
            transfer_pool,
            memory: Memory::new(&context),
            stream: StreamPool::default(),
            pool: None,
            heaps: Vec::new(),
            pipeline_cache: vk::PipelineCache::null(),
            saved_cache: 0,
            cache_file: None,
            progress: Arc::default(),
            context,
        })
    }

    pub fn caps(&self) -> GpuCaps {
        GpuCaps {
            name: self.context.name.clone(),
            mesh_shaders: self.context.mesh.is_some(),
            rays: self.context.rays,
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
        let buffer = Buffer::new(&self.context, &mut self.memory, size, kind)?;
        self.buffers.push(Some(buffer));
        let id = BufferId(self.buffers.len() as u32 - 1);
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
        self.wait_idle()?;
        if let Some(buffer) = self.buffers[id.0 as usize].take() {
            buffer.destroy(&self.context, &mut self.memory);
        }
        Ok(())
    }

    pub fn create_image(&mut self, desc: ImageDesc) -> Result<ImageId> {
        let image = Image::new(&self.context, &mut self.memory, desc)?;
        self.initialize_layout(image.raw, desc)?;
        self.add_scoped_image(image)
    }

    pub fn create_target(&mut self, desc: ImageDesc) -> Result<ImageId> {
        let image = Image::target(&self.context, &mut self.memory, desc)?;
        self.initialize_layout(image.raw, desc)?;
        self.add_image(image, None)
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
        if let Some(slice) = old.dedicated {
            self.memory.release_dedicated(&self.context, slice);
        }
        let image = Image::target(&self.context, &mut self.memory, desc)?;
        self.initialize_layout(image.raw, desc)?;
        self.add_image(image, Some(id)).map(|_| ())
    }

    pub(crate) fn add_scoped_image(&mut self, image: Image) -> Result<ImageId> {
        let slot = self.stream.vacant_slot();
        let id = self.add_image(image, slot)?;
        self.scopes.note_image(id);
        Ok(id)
    }

    pub(crate) fn add_image(&mut self, image: Image, slot: Option<ImageId>) -> Result<ImageId> {
        let id = slot.unwrap_or(ImageId(self.images.len() as u32));
        if id.0 >= MAX_IMAGES {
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

    fn compile_pipelines(&self, shaders: &[Vec<u32>], constants: &[u32]) -> Result<Vec<vk::Pipeline>> {
        let entries: Vec<_> = (0..constants.len() as u32)
            .map(|id| vk::SpecializationMapEntry {
                constant_id: id,
                offset: id * 4,
                size: 4,
            })
            .collect();
        let special = vk::SpecializationInfo::default()
            .map_entries(&entries)
            .data(bytemuck::cast_slice(constants));
        let (device, layout, cache) = (&self.context.device, self.layout, self.pipeline_cache);
        let progress = &*self.progress;
        progress.expect(shaders.len());
        parallel::map(shaders, |code| {
            let info = vk::ShaderModuleCreateInfo::default().code(code);
            let module =
                unsafe { device.create_shader_module(&info, None) }.map_err(failed("create shader"))?;
            let stage = vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::COMPUTE)
                .module(module)
                .name(c"main")
                .specialization_info(&special);
            let info = [vk::ComputePipelineCreateInfo::default()
                .stage(stage)
                .layout(layout)];
            let result = unsafe { device.create_compute_pipelines(cache, &info, None) };
            unsafe { device.destroy_shader_module(module, None) };
            progress.finish_one();
            Ok(result.map_err(|(_, error)| failed("create pipeline")(error))?[0])
        })
    }

    pub fn create_pipelines(&mut self, shaders: &[Vec<u32>], constants: &[u32]) -> Result<Vec<PipelineId>> {
        let created = self.compile_pipelines(shaders, constants)?;
        let first = self.pipelines.len() as u32;
        self.pipelines.extend(created);
        Ok((first..self.pipelines.len() as u32).map(PipelineId).collect())
    }

    pub fn replace_pipelines(
        &mut self,
        ids: &[PipelineId],
        shaders: &[Vec<u32>],
        constants: &[u32],
    ) -> Result<()> {
        let created = self.compile_pipelines(shaders, constants)?;
        self.swap_pipelines(ids, &created)
    }

    pub(crate) fn swap_pipelines(&mut self, ids: &[PipelineId], created: &[vk::Pipeline]) -> Result<()> {
        self.wait_idle()?;
        for (id, new) in ids.iter().zip(created) {
            let old = std::mem::replace(&mut self.pipelines[id.0 as usize], *new);
            unsafe { self.context.device.destroy_pipeline(old, None) };
        }
        Ok(())
    }

    pub fn wait_idle(&self) -> Result<()> {
        unsafe { self.context.device.device_wait_idle() }.map_err(failed("wait idle"))
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        let _ = self.wait_idle();
        let _ = self.close_pool();
        #[cfg(all(feature = "dlss", windows))]
        if let Some(neural) = self.neural.take() {
            neural.destroy(self);
        }
        #[cfg(all(feature = "dlss", windows))]
        if let Some(dlss) = self.dlss.take() {
            dlss.destroy(&self.context);
        }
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
        for buffer in self.buffers.drain(..).flatten() {
            buffer.destroy(&self.context, &mut self.memory);
        }
        for image in self.images.drain(..) {
            image.destroy(&self.context);
        }
        let device = &self.context.device;
        unsafe {
            for pipeline in &self.pipelines {
                device.destroy_pipeline(*pipeline, None);
            }
            for frame in &self.frames {
                device.destroy_command_pool(frame.pool, None);
                device.destroy_fence(frame.fence, None);
                device.destroy_semaphore(frame.acquired, None);
                device.destroy_query_pool(frame.queries, None);
            }
            device.destroy_command_pool(self.transfer_pool, None);
            device.destroy_pipeline_cache(self.pipeline_cache, None);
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

fn create_sampler(context: &Context, mode: vk::SamplerAddressMode, anisotropy: f32) -> Result<vk::Sampler> {
    let info = vk::SamplerCreateInfo::default()
        .mag_filter(vk::Filter::LINEAR)
        .min_filter(vk::Filter::LINEAR)
        .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
        .address_mode_u(mode)
        .address_mode_v(mode)
        .address_mode_w(mode)
        .anisotropy_enable(anisotropy > 1.0)
        .max_anisotropy(anisotropy.min(context.max_anisotropy))
        .max_lod(vk::LOD_CLAMP_NONE);
    unsafe { context.device.create_sampler(&info, None) }.map_err(failed("create sampler"))
}

fn create_shadow_sampler(context: &Context) -> Result<vk::Sampler> {
    let edge = vk::SamplerAddressMode::CLAMP_TO_EDGE;
    let info = vk::SamplerCreateInfo::default()
        .mag_filter(vk::Filter::LINEAR)
        .min_filter(vk::Filter::LINEAR)
        .address_mode_u(edge)
        .address_mode_v(edge)
        .address_mode_w(edge)
        .compare_enable(true)
        .compare_op(vk::CompareOp::GREATER_OR_EQUAL);
    unsafe { context.device.create_sampler(&info, None) }.map_err(failed("create shadow sampler"))
}

fn create_set_layout(context: &Context, samplers: &[vk::Sampler]) -> Result<vk::DescriptorSetLayout> {
    let device = &context.device;
    let used = BINDINGS - usize::from(!context.rays);
    let binding = |index, kind, count| {
        vk::DescriptorSetLayoutBinding::default()
            .binding(index)
            .descriptor_type(kind)
            .descriptor_count(count)
            .stage_flags(context.shader_stages())
    };
    let bindings = [
        binding(0, vk::DescriptorType::SAMPLED_IMAGE, MAX_IMAGES),
        binding(1, vk::DescriptorType::STORAGE_IMAGE, MAX_IMAGES),
        binding(2, vk::DescriptorType::SAMPLER, SAMPLERS as u32).immutable_samplers(samplers),
        binding(3, vk::DescriptorType::ACCELERATION_STRUCTURE_KHR, 1),
    ];
    let array = vk::DescriptorBindingFlags::PARTIALLY_BOUND | vk::DescriptorBindingFlags::UPDATE_AFTER_BIND;
    let flags = [
        array,
        array,
        vk::DescriptorBindingFlags::empty(),
        vk::DescriptorBindingFlags::PARTIALLY_BOUND,
    ];
    let mut flags = vk::DescriptorSetLayoutBindingFlagsCreateInfo::default().binding_flags(&flags[..used]);
    let info = vk::DescriptorSetLayoutCreateInfo::default()
        .bindings(&bindings[..used])
        .flags(vk::DescriptorSetLayoutCreateFlags::UPDATE_AFTER_BIND_POOL)
        .push_next(&mut flags);
    unsafe { device.create_descriptor_set_layout(&info, None) }.map_err(failed("create set layout"))
}

fn create_set(
    device: &ash::Device,
    layout: vk::DescriptorSetLayout,
    rays: bool,
) -> Result<(vk::DescriptorPool, vk::DescriptorSet)> {
    let size = |ty, descriptor_count| vk::DescriptorPoolSize { ty, descriptor_count };
    let sizes = [
        size(vk::DescriptorType::SAMPLED_IMAGE, MAX_IMAGES),
        size(vk::DescriptorType::STORAGE_IMAGE, MAX_IMAGES),
        size(vk::DescriptorType::SAMPLER, SAMPLERS as u32),
        size(vk::DescriptorType::ACCELERATION_STRUCTURE_KHR, 1),
    ];
    let info = vk::DescriptorPoolCreateInfo::default()
        .max_sets(1)
        .pool_sizes(&sizes[..BINDINGS - usize::from(!rays)])
        .flags(vk::DescriptorPoolCreateFlags::UPDATE_AFTER_BIND);
    let pool = unsafe { device.create_descriptor_pool(&info, None) }.map_err(failed("create pool"))?;
    let layouts = [layout];
    let info = vk::DescriptorSetAllocateInfo::default()
        .descriptor_pool(pool)
        .set_layouts(&layouts);
    let sets = unsafe { device.allocate_descriptor_sets(&info) }.map_err(failed("allocate set"))?;
    Ok((pool, sets[0]))
}

fn create_pool(context: &Context) -> Result<vk::CommandPool> {
    let info = vk::CommandPoolCreateInfo::default()
        .queue_family_index(context.family)
        .flags(vk::CommandPoolCreateFlags::TRANSIENT | vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);
    unsafe { context.device.create_command_pool(&info, None) }.map_err(failed("create command pool"))
}

fn create_frame(context: &Context) -> Result<FrameSlot> {
    let device = &context.device;
    let pool = create_pool(context)?;
    let info = vk::CommandBufferAllocateInfo::default()
        .command_pool(pool)
        .command_buffer_count(1);
    let commands = unsafe { device.allocate_command_buffers(&info) }.map_err(failed("allocate commands"))?[0];
    let fence_info = vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);
    let fence = unsafe { device.create_fence(&fence_info, None) }.map_err(failed("create fence"))?;
    let acquired = unsafe { device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None) }
        .map_err(failed("create semaphore"))?;
    let query_info = vk::QueryPoolCreateInfo::default()
        .query_type(vk::QueryType::TIMESTAMP)
        .query_count(MAX_PASSES * 2);
    let queries =
        unsafe { device.create_query_pool(&query_info, None) }.map_err(failed("create query pool"))?;
    Ok(FrameSlot {
        pool,
        commands,
        fence,
        acquired,
        queries,
        passes: RefCell::new(Vec::with_capacity(MAX_PASSES as usize)),
    })
}
