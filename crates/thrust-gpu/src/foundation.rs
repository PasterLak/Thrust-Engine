use crate::context::Context;
use crate::device::{FRAMES, Gpu, MAX_IMAGES, MAX_PASSES, PUSH_BYTES};
use crate::failed;
use ash::vk;
use std::cell::RefCell;
use thrust_core::Result;

const BINDINGS: usize = 4;
const ANISOTROPIES: [f32; 4] = [2.0, 4.0, 8.0, 16.0];
pub(crate) const SAMPLERS: usize = 3 + ANISOTROPIES.len();

pub(crate) struct FrameSlot {
    pub pool: vk::CommandPool,
    pub commands: vk::CommandBuffer,
    pub fence: vk::Fence,
    pub acquired: vk::Semaphore,
    pub bound: vk::Semaphore,
    pub queries: vk::QueryPool,
    pub passes: RefCell<Vec<&'static str>>,
}

impl FrameSlot {
    pub fn destroy(&self, device: &ash::Device) {
        unsafe {
            device.destroy_command_pool(self.pool, None);
            device.destroy_fence(self.fence, None);
            device.destroy_semaphore(self.acquired, None);
            device.destroy_semaphore(self.bound, None);
            device.destroy_query_pool(self.queries, None);
        }
    }

    fn fill(&mut self, context: &Context) -> Result<()> {
        let device = &context.device;
        self.pool = create_pool(context)?;
        let info = vk::CommandBufferAllocateInfo::default()
            .command_pool(self.pool)
            .command_buffer_count(1);
        self.commands =
            unsafe { device.allocate_command_buffers(&info) }.map_err(failed("allocate commands"))?[0];
        let fence = vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);
        self.fence = unsafe { device.create_fence(&fence, None) }.map_err(failed("create fence"))?;
        for semaphore in [&mut self.acquired, &mut self.bound] {
            *semaphore = unsafe { device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None) }
                .map_err(failed("create semaphore"))?;
        }
        let queries = vk::QueryPoolCreateInfo::default()
            .query_type(vk::QueryType::TIMESTAMP)
            .query_count(MAX_PASSES * 2);
        self.queries =
            unsafe { device.create_query_pool(&queries, None) }.map_err(failed("create query pool"))?;
        Ok(())
    }
}

impl Gpu {
    pub(crate) fn lay_foundation(&mut self) -> Result<()> {
        let context = &self.context;
        let repeat = vk::SamplerAddressMode::REPEAT;
        self.samplers[0] = create_sampler(context, repeat, 1.0)?;
        self.samplers[1] = create_sampler(context, vk::SamplerAddressMode::CLAMP_TO_EDGE, 1.0)?;
        for (sampler, anisotropy) in self.samplers[2..].iter_mut().zip(ANISOTROPIES) {
            *sampler = create_sampler(context, repeat, anisotropy)?;
        }
        self.samplers[SAMPLERS - 1] = create_shadow_sampler(context)?;
        self.set_layout = create_set_layout(context, &self.samplers)?;
        self.descriptor_pool = create_descriptor_pool(context)?;
        let set_layouts = [self.set_layout];
        let info = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(self.descriptor_pool)
            .set_layouts(&set_layouts);
        self.set =
            unsafe { context.device.allocate_descriptor_sets(&info) }.map_err(failed("allocate set"))?[0];
        let push = [vk::PushConstantRange::default()
            .stage_flags(context.shader_stages())
            .size(PUSH_BYTES)];
        let info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(&set_layouts)
            .push_constant_ranges(&push);
        self.layout = unsafe { context.device.create_pipeline_layout(&info, None) }
            .map_err(failed("create pipeline layout"))?;
        for _ in 0..FRAMES {
            self.frames.push(create_frame(context)?);
        }
        self.transfer_pool = create_pool(context)?;
        Ok(())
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

fn create_descriptor_pool(context: &Context) -> Result<vk::DescriptorPool> {
    let size = |ty, descriptor_count| vk::DescriptorPoolSize { ty, descriptor_count };
    let sizes = [
        size(vk::DescriptorType::SAMPLED_IMAGE, MAX_IMAGES),
        size(vk::DescriptorType::STORAGE_IMAGE, MAX_IMAGES),
        size(vk::DescriptorType::SAMPLER, SAMPLERS as u32),
        size(vk::DescriptorType::ACCELERATION_STRUCTURE_KHR, 1),
    ];
    let info = vk::DescriptorPoolCreateInfo::default()
        .max_sets(1)
        .pool_sizes(&sizes[..BINDINGS - usize::from(!context.rays)])
        .flags(vk::DescriptorPoolCreateFlags::UPDATE_AFTER_BIND);
    unsafe { context.device.create_descriptor_pool(&info, None) }.map_err(failed("create pool"))
}

fn create_pool(context: &Context) -> Result<vk::CommandPool> {
    let info = vk::CommandPoolCreateInfo::default()
        .queue_family_index(context.family)
        .flags(vk::CommandPoolCreateFlags::TRANSIENT | vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);
    unsafe { context.device.create_command_pool(&info, None) }.map_err(failed("create command pool"))
}

fn create_frame(context: &Context) -> Result<FrameSlot> {
    let mut frame = FrameSlot {
        pool: vk::CommandPool::null(),
        commands: vk::CommandBuffer::null(),
        fence: vk::Fence::null(),
        acquired: vk::Semaphore::null(),
        bound: vk::Semaphore::null(),
        queries: vk::QueryPool::null(),
        passes: RefCell::new(Vec::with_capacity(MAX_PASSES as usize)),
    };
    match frame.fill(context) {
        Ok(()) => Ok(frame),
        Err(error) => {
            frame.destroy(&context.device);
            Err(error)
        }
    }
}
