use crate::commands::Commands;
use crate::context::Context;
use crate::device::{Gpu, PipelineId};
use crate::failed;
use crate::features::has_extension;
use crate::resources::{BufferId, BufferKind};
use ash::{khr, vk};
use std::ffi::{CStr, c_void};
use std::ptr::null_mut;
use thrust_core::{Error, Result, bytemuck};

const REORDER: &CStr = c"VK_EXT_ray_tracing_invocation_reorder";
const REORDERS: u32 = 1;

#[repr(C)]
struct ReorderFeatures {
    kind: vk::StructureType,
    next: *mut c_void,
    reorder: vk::Bool32,
}

#[repr(C)]
struct ReorderProperties {
    kind: vk::StructureType,
    next: *mut c_void,
    hint: u32,
    most_records: u32,
}

unsafe impl vk::ExtendsDeviceCreateInfo for ReorderFeatures {}
unsafe impl vk::ExtendsPhysicalDeviceFeatures2 for ReorderFeatures {}
unsafe impl vk::ExtendsPhysicalDeviceProperties2 for ReorderProperties {}

impl ReorderFeatures {
    fn new(wanted: bool) -> Self {
        Self {
            kind: vk::StructureType::from_raw(1_000_581_000),
            next: null_mut(),
            reorder: wanted.into(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LaunchKind {
    Plain,
    Sorted,
}

pub(crate) struct Launch {
    pub kind: LaunchKind,
    device: khr::ray_tracing_pipeline::Device,
    handle: usize,
    alignment: u64,
}

pub(crate) struct Launched {
    pipeline: PipelineId,
    table: BufferId,
    region: vk::StridedDeviceAddressRegionKHR,
}

pub(crate) struct LaunchFeatures {
    pipeline: vk::PhysicalDeviceRayTracingPipelineFeaturesKHR<'static>,
    reorder: ReorderFeatures,
}

impl LaunchKind {
    pub(crate) fn find(
        instance: &ash::Instance,
        physical: vk::PhysicalDevice,
        always: bool,
    ) -> Result<Option<Self>> {
        if !has_extension(instance, physical, khr::ray_tracing_pipeline::NAME)? {
            return Ok(None);
        }
        if has_extension(instance, physical, REORDER)? {
            let mut feature = ReorderFeatures::new(false);
            let mut features = vk::PhysicalDeviceFeatures2::default().push_next(&mut feature);
            unsafe { instance.get_physical_device_features2(physical, &mut features) };
            let mut property = ReorderProperties {
                kind: vk::StructureType::from_raw(1_000_581_001),
                next: null_mut(),
                hint: 0,
                most_records: 0,
            };
            let mut properties = vk::PhysicalDeviceProperties2::default().push_next(&mut property);
            unsafe { instance.get_physical_device_properties2(physical, &mut properties) };
            if feature.reorder == vk::TRUE && property.hint == REORDERS {
                return Ok(Some(Self::Sorted));
            }
        }
        Ok(always.then_some(Self::Plain))
    }

    pub(crate) fn extensions(self) -> impl Iterator<Item = &'static CStr> {
        let reorder = (self == Self::Sorted).then_some(REORDER);
        [khr::ray_tracing_pipeline::NAME].into_iter().chain(reorder)
    }
}

impl LaunchFeatures {
    pub fn new() -> Self {
        Self {
            pipeline: vk::PhysicalDeviceRayTracingPipelineFeaturesKHR::default().ray_tracing_pipeline(true),
            reorder: ReorderFeatures::new(true),
        }
    }

    pub fn attach<'a>(
        &'a mut self,
        info: vk::DeviceCreateInfo<'a>,
        kind: LaunchKind,
    ) -> vk::DeviceCreateInfo<'a> {
        let info = info.push_next(&mut self.pipeline);
        match kind {
            LaunchKind::Plain => info,
            LaunchKind::Sorted => info.push_next(&mut self.reorder),
        }
    }
}

impl Launch {
    pub fn new(
        instance: &ash::Instance,
        device: &ash::Device,
        physical: vk::PhysicalDevice,
        kind: LaunchKind,
    ) -> Self {
        let mut found = vk::PhysicalDeviceRayTracingPipelinePropertiesKHR::default();
        let mut properties = vk::PhysicalDeviceProperties2::default().push_next(&mut found);
        unsafe { instance.get_physical_device_properties2(physical, &mut properties) };
        Self {
            kind,
            device: khr::ray_tracing_pipeline::Device::new(instance, device),
            handle: found.shader_group_handle_size as usize,
            alignment: u64::from(found.shader_group_base_alignment.max(1)),
        }
    }
}

impl Context {
    fn launch(&self) -> Result<&Launch> {
        let missing = || Error::new("gpu.launch", "ray tracing pipelines are not switched on");
        self.launch.as_ref().ok_or_else(missing)
    }
}

impl Gpu {
    pub fn create_launch_pipeline(&mut self, code: &[u32], constants: &[u32]) -> Result<PipelineId> {
        let launch = self.context.launch()?;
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
        let device = &self.context.device;
        let module_info = vk::ShaderModuleCreateInfo::default().code(code);
        let module =
            unsafe { device.create_shader_module(&module_info, None) }.map_err(failed("create shader"))?;
        let stages = [vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::RAYGEN_KHR)
            .module(module)
            .name(c"main")
            .specialization_info(&special)];
        let groups = [vk::RayTracingShaderGroupCreateInfoKHR::default()
            .ty(vk::RayTracingShaderGroupTypeKHR::GENERAL)
            .general_shader(0)
            .closest_hit_shader(vk::SHADER_UNUSED_KHR)
            .any_hit_shader(vk::SHADER_UNUSED_KHR)
            .intersection_shader(vk::SHADER_UNUSED_KHR)];
        let info = [vk::RayTracingPipelineCreateInfoKHR::default()
            .stages(&stages)
            .groups(&groups)
            .max_pipeline_ray_recursion_depth(1)
            .layout(self.layout)];
        let deferred = vk::DeferredOperationKHR::null();
        let made = unsafe {
            launch
                .device
                .create_ray_tracing_pipelines(deferred, self.kept.raw, &info, None)
        };
        unsafe { device.destroy_shader_module(module, None) };
        let pipeline = made.map_err(|(_, error)| failed("create launch pipeline")(error))?[0];
        let id = PipelineId(self.pipelines.len() as u32);
        self.pipelines.push(pipeline);
        let (size, alignment) = (launch.handle, launch.alignment);
        let handle = unsafe {
            launch
                .device
                .get_ray_tracing_shader_group_handles(pipeline, 0, 1, size)
        };
        let handle = handle.map_err(failed("read shader handle"))?;
        let bytes = (size as u64).next_multiple_of(alignment);
        let table = self.create_buffer(bytes + alignment, BufferKind::Upload)?;
        let start = self.address(table)?;
        let place = start.next_multiple_of(alignment);
        self.write(table, place - start, &handle)?;
        self.launched.push(Launched {
            pipeline: id,
            table,
            region: vk::StridedDeviceAddressRegionKHR::default()
                .device_address(place)
                .stride(bytes)
                .size(bytes),
        });
        Ok(id)
    }
}

impl Commands<'_> {
    pub(crate) fn launch(
        &mut self,
        name: &'static str,
        pipeline: PipelineId,
        push: &[u8],
        size: [u32; 2],
    ) -> Result<()> {
        let gpu = &self.gpu;
        let launch = gpu.context.launch()?;
        let unknown = || Error::new("gpu.launch", format!("{name} has no launch pipeline"));
        let launched = gpu.launched.iter().find(|launched| launched.pipeline == pipeline);
        let launched = launched.ok_or_else(unknown)?;
        gpu.buffer(launched.table)?;
        let (raw_pipeline, layout) = (gpu.pipelines[pipeline.0 as usize], gpu.layout);
        let (stages, none) = (
            gpu.context.shader_stages(),
            vk::StridedDeviceAddressRegionKHR::default(),
        );
        self.timed(name, |device, raw| unsafe {
            device.cmd_bind_pipeline(raw, vk::PipelineBindPoint::RAY_TRACING_KHR, raw_pipeline);
            device.cmd_push_constants(raw, layout, stages, 0, push);
            launch
                .device
                .cmd_trace_rays(raw, &launched.region, &none, &none, &none, size[0], size[1], 1);
        });
        Ok(())
    }
}
