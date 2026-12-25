use crate::failed;
use crate::host::{DeviceHost, handle, loader, pointer};
use ash::{ext, khr, vk};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use std::any::Any;
use std::ffi::{CStr, c_char, c_void};
use std::sync::atomic::{AtomicU32, Ordering};
use thrust_core::{Error, Result};

const VALIDATION: &CStr = c"VK_LAYER_KHRONOS_validation";
static VALIDATION_MESSAGES: AtomicU32 = AtomicU32::new(0);

pub trait SharedWindow: HasWindowHandle + HasDisplayHandle + Clone + Send + 'static {}

impl<W: HasWindowHandle + HasDisplayHandle + Clone + Send + 'static> SharedWindow for W {}

pub(crate) struct Context {
    pub entry: ash::Entry,
    pub instance: ash::Instance,
    pub device: ash::Device,
    pub physical: vk::PhysicalDevice,
    pub queue: vk::Queue,
    pub family: u32,
    pub accel: khr::acceleration_structure::Device,
    pub mesh: Option<ext::mesh_shader::Device>,
    pub surface_loader: khr::surface::Instance,
    pub surface: vk::SurfaceKHR,
    pub name: String,
    pub scratch_alignment: u64,
    pub max_anisotropy: f32,
    pub timestamp_period: f32,
    pub direct_flip: bool,
    pub stretches: bool,
    pub rays: bool,
    #[cfg(all(feature = "dlss", windows))]
    pub dlss_ready: bool,
    messenger: Option<(ext::debug_utils::Instance, vk::DebugUtilsMessengerEXT)>,
    _window: Option<Box<dyn Any>>,
}

pub(crate) fn validation_messages() -> u32 {
    VALIDATION_MESSAGES.load(Ordering::Relaxed)
}

unsafe extern "system" fn on_message(
    _: vk::DebugUtilsMessageSeverityFlagsEXT,
    _: vk::DebugUtilsMessageTypeFlagsEXT,
    data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    _: *mut c_void,
) -> vk::Bool32 {
    if VALIDATION_MESSAGES.fetch_add(1, Ordering::Relaxed) < 8 {
        let text = unsafe { CStr::from_ptr((*data).p_message) };
        eprintln!("validation: {}", text.to_string_lossy());
    }
    vk::FALSE
}

struct Shown {
    display: RawDisplayHandle,
    window: RawWindowHandle,
    owner: Box<dyn Any>,
}

impl Context {
    pub fn new<W: SharedWindow>(window: Option<&W>, validation: bool, rays: bool) -> Result<Self> {
        let Some(window) = window else {
            return Self::create(None, validation, rays, None);
        };
        let display = window
            .display_handle()
            .map_err(Error::wrap("gpu.window", "display handle"))?;
        let handle = window
            .window_handle()
            .map_err(Error::wrap("gpu.window", "window handle"))?;
        let shown = Shown {
            display: display.as_raw(),
            window: handle.as_raw(),
            owner: Box::new(window.clone()),
        };
        Self::create(Some(shown), validation, rays, None)
    }

    pub fn hosted(validation: bool, host: &mut dyn DeviceHost) -> Result<Self> {
        Self::create(None, validation, true, Some(host))
    }

    fn create(
        shown: Option<Shown>,
        validation: bool,
        rays: bool,
        mut host: Option<&mut dyn DeviceHost>,
    ) -> Result<Self> {
        let entry = unsafe { ash::Entry::load() }.map_err(Error::wrap("gpu.loader", "Vulkan loader"))?;
        let validation = validation && has_validation_layer(&entry)?;
        let instance = create_instance(
            &entry,
            shown.as_ref().map(|shown| shown.display),
            validation,
            &mut host,
        )?;
        let messenger = if validation {
            Some(create_messenger(&entry, &instance)?)
        } else {
            None
        };
        let surface_loader = khr::surface::Instance::new(&entry, &instance);
        let surface = match &shown {
            Some(shown) => {
                unsafe { ash_window::create_surface(&entry, &instance, shown.display, shown.window, None) }
                    .map_err(failed("create surface"))?
            }
            None => vk::SurfaceKHR::null(),
        };
        let (physical, family) = match &mut host {
            Some(host) => named_device(&instance, &surface_loader, *host)?,
            None => select_device(&instance, &surface_loader, surface)?,
        };
        let shows = surface != vk::SurfaceKHR::null();
        let rays = rays && has_ray_query(&instance, physical)?;
        let meshes = has_mesh_shaders(&instance, physical)?;
        let wanted = Wanted {
            present: shows,
            prioritized: false,
            rays,
            flips: shows && can_flip(&entry, &instance, physical)?,
            stretches: shows && can_stretch(&entry, &instance, physical)?,
            meshes,
            vendor: vendor_extensions(&instance, physical)?,
        };
        let device = match &mut host {
            Some(host) => with_device_info(family, wanted, |info| {
                let created = unsafe {
                    host.create_device(loader(&entry), pointer(physical), (&raw const *info).cast())
                }?;
                Ok(unsafe { ash::Device::load(instance.fp_v1_0(), handle(created)) })
            })?,
            None => create_device(&instance, physical, family, wanted)?,
        };
        let queue = unsafe { device.get_device_queue(family, 0) };
        let accel = khr::acceleration_structure::Device::new(&instance, &device);
        let mesh = meshes.then(|| ext::mesh_shader::Device::new(&instance, &device));
        let mut accel_properties = vk::PhysicalDeviceAccelerationStructurePropertiesKHR::default();
        let mut properties = vk::PhysicalDeviceProperties2::default().push_next(&mut accel_properties);
        unsafe { instance.get_physical_device_properties2(physical, &mut properties) };
        let base = properties.properties;
        Ok(Self {
            name: device_name(&base),
            timestamp_period: base.limits.timestamp_period,
            max_anisotropy: base.limits.max_sampler_anisotropy,
            scratch_alignment: u64::from(
                accel_properties.min_acceleration_structure_scratch_offset_alignment,
            ),
            direct_flip: wanted.flips,
            stretches: wanted.stretches,
            rays,
            entry,
            #[cfg(all(feature = "dlss", windows))]
            dlss_ready: has_dlss(&instance, physical)?,
            instance,
            device,
            physical,
            queue,
            family,
            accel,
            mesh,
            surface_loader,
            surface,
            messenger,
            _window: shown.map(|shown| shown.owner),
        })
    }

    pub fn shader_stages(&self) -> vk::ShaderStageFlags {
        let always =
            vk::ShaderStageFlags::COMPUTE | vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT;
        if self.mesh.is_some() {
            always | vk::ShaderStageFlags::MESH_EXT
        } else {
            always
        }
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        unsafe {
            self.device.destroy_device(None);
            if self.surface != vk::SurfaceKHR::null() {
                self.surface_loader.destroy_surface(self.surface, None);
            }
            if let Some((loader, messenger)) = &self.messenger {
                loader.destroy_debug_utils_messenger(*messenger, None);
            }
            self.instance.destroy_instance(None);
        }
    }
}

fn device_name(properties: &vk::PhysicalDeviceProperties) -> String {
    properties
        .device_name_as_c_str()
        .unwrap_or(c"unknown")
        .to_string_lossy()
        .into_owned()
}

fn has_validation_layer(entry: &ash::Entry) -> Result<bool> {
    let layers = unsafe { entry.enumerate_instance_layer_properties() }.map_err(failed("list layers"))?;
    let found = layers
        .iter()
        .any(|layer| layer.layer_name_as_c_str() == Ok(VALIDATION));
    if !found {
        return Err(Error::new(
            "gpu.validation",
            "validation requested, but the layer was not found",
        ));
    }
    Ok(found)
}

fn create_instance(
    entry: &ash::Entry,
    display: Option<RawDisplayHandle>,
    validation: bool,
    host: &mut Option<&mut dyn DeviceHost>,
) -> Result<ash::Instance> {
    let application = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_3);
    let mut extensions: Vec<*const c_char> = Vec::new();
    let mut layers = Vec::new();
    if let Some(display) = display {
        extensions.extend(
            ash_window::enumerate_required_extensions(display).map_err(failed("surface extensions"))?,
        );
        let known = unsafe { entry.enumerate_instance_extension_properties(None) }
            .map_err(failed("list instance extensions"))?;
        if known
            .iter()
            .any(|extension| extension.extension_name_as_c_str() == Ok(ext::swapchain_colorspace::NAME))
        {
            extensions.push(ext::swapchain_colorspace::NAME.as_ptr());
        }
        if has_capabilities2(entry)? {
            extensions.push(khr::get_surface_capabilities2::NAME.as_ptr());
            if has_instance_extension(entry, ext::surface_maintenance1::NAME)? {
                extensions.push(ext::surface_maintenance1::NAME.as_ptr());
            }
        }
    }
    if validation {
        extensions.push(ext::debug_utils::NAME.as_ptr());
        extensions.push(ext::validation_features::NAME.as_ptr());
        layers.push(VALIDATION.as_ptr());
    }
    let enabled = [vk::ValidationFeatureEnableEXT::SYNCHRONIZATION_VALIDATION];
    let mut features = vk::ValidationFeaturesEXT::default().enabled_validation_features(&enabled);
    let mut info = vk::InstanceCreateInfo::default()
        .application_info(&application)
        .enabled_extension_names(&extensions)
        .enabled_layer_names(&layers);
    if validation {
        info = info.push_next(&mut features);
    }
    match host {
        Some(host) => {
            let created = unsafe { host.create_instance(loader(entry), (&raw const info).cast()) }?;
            Ok(unsafe { ash::Instance::load(entry.static_fn(), handle(created)) })
        }
        None => unsafe { entry.create_instance(&info, None) }.map_err(failed("create instance")),
    }
}

fn create_messenger(
    entry: &ash::Entry,
    instance: &ash::Instance,
) -> Result<(ext::debug_utils::Instance, vk::DebugUtilsMessengerEXT)> {
    let loader = ext::debug_utils::Instance::new(entry, instance);
    let info = vk::DebugUtilsMessengerCreateInfoEXT::default()
        .message_severity(
            vk::DebugUtilsMessageSeverityFlagsEXT::ERROR | vk::DebugUtilsMessageSeverityFlagsEXT::WARNING,
        )
        .message_type(
            vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION | vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE,
        )
        .pfn_user_callback(Some(on_message));
    let messenger =
        unsafe { loader.create_debug_utils_messenger(&info, None) }.map_err(failed("create messenger"))?;
    Ok((loader, messenger))
}

fn select_device(
    instance: &ash::Instance,
    surface_loader: &khr::surface::Instance,
    surface: vk::SurfaceKHR,
) -> Result<(vk::PhysicalDevice, u32)> {
    let devices = unsafe { instance.enumerate_physical_devices() }.map_err(failed("list devices"))?;
    let mut best = None;
    for physical in devices {
        let properties = unsafe { instance.get_physical_device_properties(physical) };
        let score = u32::from(properties.device_type == vk::PhysicalDeviceType::DISCRETE_GPU)
            + 2 * u32::from(has_ray_query(instance, physical)?);
        if let Some(family) = suitable_family(instance, surface_loader, surface, physical)?
            && best.is_none_or(|(_, _, other)| score > other)
        {
            best = Some((physical, family, score));
        }
    }
    best.map(|(physical, family, _)| (physical, family))
        .ok_or_else(unsupported)
}

fn unsupported() -> Error {
    Error::new("gpu.unsupported", "no GPU with Vulkan 1.3")
}

fn named_device(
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

#[cfg(all(feature = "dlss", windows))]
fn has_dlss(instance: &ash::Instance, physical: vk::PhysicalDevice) -> Result<bool> {
    for name in crate::dlss::EXTENSIONS {
        if !has_extension(instance, physical, name)? {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(all(feature = "dlss", windows))]
fn vendor_extensions(
    instance: &ash::Instance,
    physical: vk::PhysicalDevice,
) -> Result<&'static [&'static CStr]> {
    let ready = has_dlss(instance, physical)?;
    Ok(if ready { &crate::dlss::EXTENSIONS } else { &[] })
}

#[cfg(not(all(feature = "dlss", windows)))]
fn vendor_extensions(_: &ash::Instance, _: vk::PhysicalDevice) -> Result<&'static [&'static CStr]> {
    Ok(&[])
}

#[derive(Clone, Copy)]
struct Wanted {
    present: bool,
    prioritized: bool,
    rays: bool,
    flips: bool,
    stretches: bool,
    meshes: bool,
    vendor: &'static [&'static CStr],
}

fn has_mesh_shaders(instance: &ash::Instance, physical: vk::PhysicalDevice) -> Result<bool> {
    if !has_extension(instance, physical, ext::mesh_shader::NAME)? {
        return Ok(false);
    }
    let mut mesh = vk::PhysicalDeviceMeshShaderFeaturesEXT::default();
    let mut features = vk::PhysicalDeviceFeatures2::default().push_next(&mut mesh);
    unsafe { instance.get_physical_device_features2(physical, &mut features) };
    Ok(mesh.mesh_shader == vk::TRUE)
}

fn has_ray_query(instance: &ash::Instance, physical: vk::PhysicalDevice) -> Result<bool> {
    Ok(has_extension(instance, physical, khr::ray_query::NAME)?
        && has_extension(instance, physical, khr::acceleration_structure::NAME)?)
}

fn has_extension(instance: &ash::Instance, physical: vk::PhysicalDevice, name: &CStr) -> Result<bool> {
    let extensions = unsafe { instance.enumerate_device_extension_properties(physical) }
        .map_err(failed("list device extensions"))?;
    Ok(extensions
        .iter()
        .any(|found| found.extension_name_as_c_str() == Ok(name)))
}

fn has_capabilities2(entry: &ash::Entry) -> Result<bool> {
    has_instance_extension(entry, khr::get_surface_capabilities2::NAME)
}

fn has_instance_extension(entry: &ash::Entry, name: &CStr) -> Result<bool> {
    let extensions = unsafe { entry.enumerate_instance_extension_properties(None) }
        .map_err(failed("list instance extensions"))?;
    Ok(extensions
        .iter()
        .any(|found| found.extension_name_as_c_str() == Ok(name)))
}

fn can_flip(entry: &ash::Entry, instance: &ash::Instance, physical: vk::PhysicalDevice) -> Result<bool> {
    Ok(has_capabilities2(entry)? && has_extension(instance, physical, ext::full_screen_exclusive::NAME)?)
}

fn can_stretch(entry: &ash::Entry, instance: &ash::Instance, physical: vk::PhysicalDevice) -> Result<bool> {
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

fn create_device(
    instance: &ash::Instance,
    physical: vk::PhysicalDevice,
    family: u32,
    wanted: Wanted,
) -> Result<ash::Device> {
    let create = |wanted| {
        with_device_info(family, wanted, |info| {
            unsafe { instance.create_device(physical, info, None) }.map_err(failed("create device"))
        })
    };
    let prioritized = Wanted {
        prioritized: true,
        ..wanted
    };
    if has_extension(instance, physical, khr::global_priority::NAME)?
        && let Ok(device) = create(prioritized)
    {
        return Ok(device);
    }
    create(wanted)
}

fn with_device_info<T>(
    family: u32,
    Wanted {
        present,
        prioritized,
        rays,
        flips,
        stretches,
        meshes,
        vendor,
    }: Wanted,
    create: impl FnOnce(&vk::DeviceCreateInfo<'_>) -> Result<T>,
) -> Result<T> {
    let priorities = [1.0];
    let mut global = vk::DeviceQueueGlobalPriorityCreateInfoKHR::default()
        .global_priority(vk::QueueGlobalPriorityKHR::HIGH);
    let mut queue = vk::DeviceQueueCreateInfo::default()
        .queue_family_index(family)
        .queue_priorities(&priorities);
    if prioritized {
        queue = queue.push_next(&mut global);
    }
    let queues = [queue];
    let mut extensions = Vec::with_capacity(16);
    if rays {
        extensions.extend([
            khr::acceleration_structure::NAME.as_ptr(),
            khr::ray_query::NAME.as_ptr(),
            khr::deferred_host_operations::NAME.as_ptr(),
        ]);
    }
    if present {
        extensions.push(khr::swapchain::NAME.as_ptr());
    }
    if flips {
        extensions.push(ext::full_screen_exclusive::NAME.as_ptr());
    }
    if stretches {
        extensions.push(ext::swapchain_maintenance1::NAME.as_ptr());
    }
    if prioritized {
        extensions.push(khr::global_priority::NAME.as_ptr());
    }
    if meshes {
        extensions.push(ext::mesh_shader::NAME.as_ptr());
    }
    extensions.extend(vendor.iter().map(|name| name.as_ptr()));
    let features = vk::PhysicalDeviceFeatures::default()
        .shader_storage_image_read_without_format(true)
        .shader_storage_image_write_without_format(true)
        .shader_int64(true)
        .depth_clamp(true)
        .shader_int16(true)
        .shader_sampled_image_array_dynamic_indexing(true)
        .sampler_anisotropy(true)
        .multi_draw_indirect(true)
        .draw_indirect_first_instance(true)
        .geometry_shader(true)
        .fragment_stores_and_atomics(true)
        .depth_clamp(true)
        .texture_compression_bc(true);
    let mut vulkan12 = vk::PhysicalDeviceVulkan12Features::default()
        .buffer_device_address(true)
        .descriptor_indexing(true)
        .runtime_descriptor_array(true)
        .descriptor_binding_partially_bound(true)
        .descriptor_binding_sampled_image_update_after_bind(true)
        .descriptor_binding_storage_image_update_after_bind(true)
        .shader_sampled_image_array_non_uniform_indexing(true)
        .scalar_block_layout(true)
        .shader_float16(true)
        .host_query_reset(true);
    let mut vulkan13 = vk::PhysicalDeviceVulkan13Features::default()
        .synchronization2(true)
        .dynamic_rendering(true)
        .maintenance4(true);
    let mut accel =
        vk::PhysicalDeviceAccelerationStructureFeaturesKHR::default().acceleration_structure(true);
    let mut ray_query = vk::PhysicalDeviceRayQueryFeaturesKHR::default().ray_query(true);
    let mut mesh = vk::PhysicalDeviceMeshShaderFeaturesEXT::default().mesh_shader(true);
    let mut info = vk::DeviceCreateInfo::default()
        .queue_create_infos(&queues)
        .enabled_extension_names(&extensions)
        .enabled_features(&features)
        .push_next(&mut vulkan12)
        .push_next(&mut vulkan13);
    let mut upkeep =
        vk::PhysicalDeviceSwapchainMaintenance1FeaturesEXT::default().swapchain_maintenance1(true);
    if stretches {
        info = info.push_next(&mut upkeep);
    }
    if rays {
        info = info.push_next(&mut accel).push_next(&mut ray_query);
    }
    if meshes {
        info = info.push_next(&mut mesh);
    }
    create(&info)
}
