use crate::failed;
use ash::{ext, khr, nv, vk};
use std::ffi::{CStr, c_char};
use thrust_core::Result;

#[derive(Clone, Copy, Default)]
pub(crate) struct PresentSupport {
    pub wait: bool,
    pub vendor: bool,
    pub queues: u32,
}

impl PresentSupport {
    pub fn find(instance: &ash::Instance, physical: vk::PhysicalDevice, family: u32) -> Result<Self> {
        let mut id = vk::PhysicalDevicePresentIdFeaturesKHR::default();
        let mut wait = vk::PhysicalDevicePresentWaitFeaturesKHR::default();
        let known = has_extension(instance, physical, khr::present_id::NAME)?
            && has_extension(instance, physical, khr::present_wait::NAME)?;
        if known {
            let mut features = vk::PhysicalDeviceFeatures2::default()
                .push_next(&mut id)
                .push_next(&mut wait);
            unsafe { instance.get_physical_device_features2(physical, &mut features) };
        }
        let wait = id.present_id == vk::TRUE && wait.present_wait == vk::TRUE;
        let families = unsafe { instance.get_physical_device_queue_family_properties(physical) };
        Ok(Self {
            wait,
            vendor: wait && has_extension(instance, physical, nv::low_latency2::NAME)?,
            queues: families[family as usize].queue_count.min(2),
        })
    }

    pub fn add_extensions(self, extensions: &mut Vec<*const c_char>) {
        if self.wait {
            extensions.extend([khr::present_id::NAME, khr::present_wait::NAME].map(CStr::as_ptr));
        }
        if self.vendor {
            extensions.push(nv::low_latency2::NAME.as_ptr());
        }
    }
}

pub(crate) fn has_mesh_shaders(instance: &ash::Instance, physical: vk::PhysicalDevice) -> Result<bool> {
    if !has_extension(instance, physical, ext::mesh_shader::NAME)? {
        return Ok(false);
    }
    let mut mesh = vk::PhysicalDeviceMeshShaderFeaturesEXT::default();
    let mut features = vk::PhysicalDeviceFeatures2::default().push_next(&mut mesh);
    unsafe { instance.get_physical_device_features2(physical, &mut features) };
    Ok(mesh.mesh_shader == vk::TRUE)
}

pub(crate) fn has_ray_query(instance: &ash::Instance, physical: vk::PhysicalDevice) -> Result<bool> {
    Ok(has_extension(instance, physical, khr::ray_query::NAME)?
        && has_extension(instance, physical, khr::acceleration_structure::NAME)?)
}

pub(crate) fn has_extension(
    instance: &ash::Instance,
    physical: vk::PhysicalDevice,
    name: &CStr,
) -> Result<bool> {
    let extensions = unsafe { instance.enumerate_device_extension_properties(physical) }
        .map_err(failed("list device extensions"))?;
    Ok(extensions
        .iter()
        .any(|found| found.extension_name_as_c_str() == Ok(name)))
}
