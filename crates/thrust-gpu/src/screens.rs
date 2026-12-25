use crate::context::has_extension;
use crate::failed;
use ash::{ext, khr, vk};
use std::ffi::CStr;
use thrust_core::Result;

pub(crate) fn has_capabilities2(entry: &ash::Entry) -> Result<bool> {
    has_instance_extension(entry, khr::get_surface_capabilities2::NAME)
}

pub(crate) fn has_instance_extension(entry: &ash::Entry, name: &CStr) -> Result<bool> {
    let extensions = unsafe { entry.enumerate_instance_extension_properties(None) }
        .map_err(failed("list instance extensions"))?;
    Ok(extensions
        .iter()
        .any(|found| found.extension_name_as_c_str() == Ok(name)))
}

pub(crate) fn can_flip(
    entry: &ash::Entry,
    instance: &ash::Instance,
    physical: vk::PhysicalDevice,
) -> Result<bool> {
    Ok(has_capabilities2(entry)? && has_extension(instance, physical, ext::full_screen_exclusive::NAME)?)
}

pub(crate) fn can_stretch(
    entry: &ash::Entry,
    instance: &ash::Instance,
    physical: vk::PhysicalDevice,
) -> Result<bool> {
    if !has_capabilities2(entry)?
        || !has_instance_extension(entry, ext::surface_maintenance1::NAME)?
        || !has_extension(instance, physical, ext::swapchain_maintenance1::NAME)?
    {
        return Ok(false);
    }
    let mut upkeep = vk::PhysicalDeviceSwapchainMaintenance1FeaturesEXT::default();
    let mut features = vk::PhysicalDeviceFeatures2::default().push_next(&mut upkeep);
    unsafe { instance.get_physical_device_features2(physical, &mut features) };
    Ok(upkeep.swapchain_maintenance1 == vk::TRUE)
}
