use crate::failed;
use crate::features::{has_mesh_shaders, has_ray_query};
use crate::host::{DeviceHost, handle, pointer};
use ash::{khr, vk};
use thrust_core::{Error, Result};

pub(crate) fn select_device(
    instance: &ash::Instance,
    surface_loader: &khr::surface::Instance,
    surface: vk::SurfaceKHR,
) -> Result<(vk::PhysicalDevice, u32)> {
    let devices = unsafe { instance.enumerate_physical_devices() }.map_err(failed("list devices"))?;
    let mut best = None;
    for physical in devices {
        let properties = unsafe { instance.get_physical_device_properties(physical) };
        let score = score(
            properties.device_type,
            has_ray_query(instance, physical)?,
            has_mesh_shaders(instance, physical)?,
        );
        if let Some(family) = suitable_family(instance, surface_loader, surface, physical)?
            && best.is_none_or(|(_, _, other)| score > other)
        {
            best = Some((physical, family, score));
        }
    }
    best.map(|(physical, family, _)| (physical, family))
        .ok_or_else(unsupported)
}

fn score(kind: vk::PhysicalDeviceType, rays: bool, meshes: bool) -> [bool; 4] {
    let draws = rays || meshes;
    let real = kind != vk::PhysicalDeviceType::CPU;
    let discrete = kind == vk::PhysicalDeviceType::DISCRETE_GPU;
    [draws, real, rays, discrete]
}

fn unsupported() -> Error {
    Error::new("gpu.unsupported", "no GPU with Vulkan 1.3")
}

pub(crate) fn named_device(
    instance: &ash::Instance,
    surface_loader: &khr::surface::Instance,
    host: &mut dyn DeviceHost,
) -> Result<(vk::PhysicalDevice, u32)> {
    let physical = handle(unsafe { host.physical_device(pointer(instance.handle())) }?);
    let family = suitable_family(instance, surface_loader, vk::SurfaceKHR::null(), physical)?;
    Ok((physical, family.ok_or_else(unsupported)?))
}

fn suitable_family(
    instance: &ash::Instance,
    surface_loader: &khr::surface::Instance,
    surface: vk::SurfaceKHR,
    physical: vk::PhysicalDevice,
) -> Result<Option<u32>> {
    let properties = unsafe { instance.get_physical_device_properties(physical) };
    if properties.api_version < vk::API_VERSION_1_3 {
        return Ok(None);
    }
    let families = unsafe { instance.get_physical_device_queue_family_properties(physical) };
    let family = (0u32..).zip(&families).find(|(index, family)| {
        let presents = surface == vk::SurfaceKHR::null()
            || unsafe { surface_loader.get_physical_device_surface_support(physical, *index, surface) }
                .unwrap_or(false);
        presents
            && family
                .queue_flags
                .contains(vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE)
    });
    Ok(family.map(|(index, _)| index))
}

pub(crate) fn has_pages(instance: &ash::Instance, physical: vk::PhysicalDevice, family: u32) -> bool {
    let features = unsafe { instance.get_physical_device_features(physical) };
    let families = unsafe { instance.get_physical_device_queue_family_properties(physical) };
    let binds = families
        .get(family as usize)
        .is_some_and(|family| family.queue_flags.contains(vk::QueueFlags::SPARSE_BINDING));
    binds && features.sparse_binding == vk::TRUE && features.sparse_residency_image2_d == vk::TRUE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_software_driver_is_taken_only_when_no_card_can_draw() {
        let software = score(vk::PhysicalDeviceType::CPU, true, true);
        let [discrete, integrated] = [
            vk::PhysicalDeviceType::DISCRETE_GPU,
            vk::PhysicalDeviceType::INTEGRATED_GPU,
        ];
        assert!(score(discrete, false, true) > software);
        assert!(score(integrated, false, true) > software);
        assert!(score(integrated, false, false) < software);
        assert!(score(discrete, true, true) > score(integrated, true, true));
        assert!(score(integrated, true, true) > score(discrete, false, true));
    }
}
