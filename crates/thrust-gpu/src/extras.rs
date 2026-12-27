use ash::vk;
use std::ffi::{CStr, CString};
use thrust_core::Result;

#[cfg(all(feature = "upscalers", windows))]
use crate::xess;
#[cfg(all(feature = "upscalers", windows))]
use std::ffi::c_void;
#[cfg(all(any(feature = "upscalers", feature = "dlss"), windows))]
use std::path::{Path, PathBuf};
#[cfg(all(any(feature = "upscalers", feature = "dlss"), windows))]
use thrust_core::Error;

#[cfg(all(feature = "upscalers", windows))]
const FLOAT8: &CStr = c"VK_EXT_shader_float8";
#[cfg(all(feature = "upscalers", windows))]
const DERIVATIVES: &CStr = c"VK_KHR_compute_shader_derivatives";

#[derive(Default)]
pub(crate) struct Extras {
    instance: Vec<CString>,
    device: Vec<CString>,
    #[cfg(all(feature = "upscalers", windows))]
    pub xess: Option<xess::Requirements>,
    #[cfg(all(feature = "upscalers", windows))]
    known: Known,
}

#[cfg(all(feature = "upscalers", windows))]
#[derive(Default)]
struct Known {
    half_buffers: bool,
    bytes: bool,
    byte_buffers: bool,
    mixed_buffers: bool,
    memory_model: bool,
    device_memory_model: bool,
    dot_product: bool,
    group_sizes: bool,
    full_groups: bool,
    matrices: bool,
    small_floats: bool,
    small_float_matrices: bool,
    line_derivatives: bool,
    quad_derivatives: bool,
}

#[cfg(all(feature = "upscalers", windows))]
#[repr(C)]
pub(crate) struct Float8Features {
    kind: vk::StructureType,
    next: *mut c_void,
    scalars: vk::Bool32,
    matrices: vk::Bool32,
}

#[cfg(all(feature = "upscalers", windows))]
impl Default for Float8Features {
    fn default() -> Self {
        Self {
            kind: vk::StructureType::from_raw(1_000_567_000),
            next: std::ptr::null_mut(),
            scalars: vk::FALSE,
            matrices: vk::FALSE,
        }
    }
}

#[cfg(all(feature = "upscalers", windows))]
unsafe impl vk::ExtendsDeviceCreateInfo for Float8Features {}
#[cfg(all(feature = "upscalers", windows))]
unsafe impl vk::ExtendsPhysicalDeviceFeatures2 for Float8Features {}

#[derive(Default)]
pub(crate) struct ExtraFeatures<'a> {
    #[cfg(all(feature = "upscalers", windows))]
    vulkan11: vk::PhysicalDeviceVulkan11Features<'a>,
    #[cfg(all(feature = "upscalers", windows))]
    matrices: vk::PhysicalDeviceCooperativeMatrixFeaturesKHR<'a>,
    #[cfg(all(feature = "upscalers", windows))]
    small_floats: Float8Features,
    #[cfg(all(feature = "upscalers", windows))]
    derivatives: vk::PhysicalDeviceComputeShaderDerivativesFeaturesNV<'a>,
    #[cfg(not(all(feature = "upscalers", windows)))]
    _nothing: std::marker::PhantomData<&'a ()>,
}

#[cfg(all(any(feature = "upscalers", feature = "dlss"), windows))]
const REPOSITORY: Option<&str> = match option_env!("THRUST_PACKED") {
    Some(_) => None,
    None => Some(env!("CARGO_MANIFEST_DIR")),
};

#[cfg(all(any(feature = "upscalers", feature = "dlss"), windows))]
pub fn vendor_folder(name: &str, in_repository: &str) -> Result<PathBuf> {
    let program = std::env::current_exe().map_err(Error::wrap("gpu.library", name))?;
    let beside = program.parent().unwrap_or(&program).join(name);
    let repository = REPOSITORY.filter(|_| !beside.is_dir());
    Ok(repository.map_or(beside, |crate_folder| {
        Path::new(crate_folder)
            .join("../../third_party/sdk")
            .join(in_repository)
    }))
}

#[cfg(all(feature = "upscalers", windows))]
pub(crate) fn open(code: &'static str, path: &Path) -> Result<libloading::Library> {
    unsafe { libloading::Library::new(path) }
        .map_err(|error| Error::new(code, format!("{}: {error}", path.display())))
}

#[cfg(all(feature = "upscalers", windows))]
pub(crate) fn address(
    code: &'static str,
    library: &libloading::Library,
    name: &CStr,
) -> Result<*const c_void> {
    unsafe { library.get::<*const c_void>(name.to_bytes_with_nul()) }
        .map(|symbol| *symbol)
        .map_err(|error| Error::new(code, error.to_string()))
}

impl Extras {
    pub fn find() -> Self {
        #[cfg(all(feature = "upscalers", windows))]
        if let Ok((requirements, instance)) = xess::Requirements::load() {
            return Self {
                instance,
                xess: Some(requirements),
                ..Self::default()
            };
        }
        Self::default()
    }

    pub fn instance_names(&self) -> &[CString] {
        &self.instance
    }

    pub fn device_names(&self) -> &[CString] {
        &self.device
    }

    fn want(&mut self, names: impl IntoIterator<Item = CString>) {
        for name in names {
            if !self.device.contains(&name) {
                self.device.push(name);
            }
        }
    }

    pub fn examine(
        &mut self,
        instance: &ash::Instance,
        physical: vk::PhysicalDevice,
        vendor: &[&CStr],
    ) -> Result<()> {
        self.want(vendor.iter().map(|name| CString::from(*name)));
        #[cfg(all(feature = "upscalers", windows))]
        {
            self.known = Known::of(instance, physical)?;
            if self.known.matrices {
                self.want([CString::from(ash::khr::cooperative_matrix::NAME)]);
            }
            if self.known.small_floats {
                self.want([CString::from(FLOAT8)]);
            }
            if self.known.line_derivatives {
                self.want([CString::from(DERIVATIVES)]);
            }
            if let Some(xess) = &mut self.xess {
                let names = xess.examine(instance.handle(), physical);
                self.want(names);
            }
        }
        #[cfg(not(all(feature = "upscalers", windows)))]
        let _ = (instance, physical);
        Ok(())
    }

    #[cfg(all(feature = "upscalers", windows))]
    pub fn features(
        &self,
        vulkan12: &mut vk::PhysicalDeviceVulkan12Features<'_>,
        vulkan13: &mut vk::PhysicalDeviceVulkan13Features<'_>,
    ) -> ExtraFeatures<'static> {
        let known = &self.known;
        vulkan12.shader_int8 = known.bytes.into();
        vulkan12.storage_buffer8_bit_access = known.byte_buffers.into();
        vulkan12.shader_storage_buffer_array_non_uniform_indexing = known.mixed_buffers.into();
        vulkan12.vulkan_memory_model = known.memory_model.into();
        vulkan12.vulkan_memory_model_device_scope = known.device_memory_model.into();
        vulkan13.shader_integer_dot_product = known.dot_product.into();
        vulkan13.subgroup_size_control = known.group_sizes.into();
        vulkan13.compute_full_subgroups = known.full_groups.into();
        ExtraFeatures {
            vulkan11: vk::PhysicalDeviceVulkan11Features::default()
                .storage_buffer16_bit_access(known.half_buffers),
            matrices: vk::PhysicalDeviceCooperativeMatrixFeaturesKHR::default().cooperative_matrix(true),
            small_floats: Float8Features {
                scalars: known.small_floats.into(),
                matrices: known.small_float_matrices.into(),
                ..Float8Features::default()
            },
            derivatives: vk::PhysicalDeviceComputeShaderDerivativesFeaturesNV::default()
                .compute_derivative_group_linear(known.line_derivatives)
                .compute_derivative_group_quads(known.quad_derivatives),
        }
    }

    #[cfg(not(all(feature = "upscalers", windows)))]
    pub fn features(
        &self,
        _: &mut vk::PhysicalDeviceVulkan12Features<'_>,
        _: &mut vk::PhysicalDeviceVulkan13Features<'_>,
    ) -> ExtraFeatures<'static> {
        ExtraFeatures::default()
    }

    #[cfg(all(feature = "upscalers", windows))]
    pub fn attach<'a>(
        &self,
        info: vk::DeviceCreateInfo<'a>,
        more: &'a mut ExtraFeatures<'_>,
    ) -> vk::DeviceCreateInfo<'a> {
        let mut info = info.push_next(&mut more.vulkan11);
        if self.known.matrices {
            info = info.push_next(&mut more.matrices);
        }
        if self.known.small_floats {
            info = info.push_next(&mut more.small_floats);
        }
        if self.known.line_derivatives {
            info = info.push_next(&mut more.derivatives);
        }
        if let Some(xess) = &self.xess {
            info.p_next = xess.extend(info.p_next);
        }
        info
    }

    #[cfg(not(all(feature = "upscalers", windows)))]
    pub fn attach<'a>(
        &self,
        info: vk::DeviceCreateInfo<'a>,
        _: &'a mut ExtraFeatures<'_>,
    ) -> vk::DeviceCreateInfo<'a> {
        info
    }
}

#[cfg(all(feature = "upscalers", windows))]
impl Known {
    fn of(instance: &ash::Instance, physical: vk::PhysicalDevice) -> Result<Self> {
        let extensions = unsafe { instance.enumerate_device_extension_properties(physical) }
            .map_err(crate::failed("list device extensions"))?;
        let has = |name: &CStr| {
            extensions
                .iter()
                .any(|found| found.extension_name_as_c_str() == Ok(name))
        };
        let (has_matrices, has_floats) = (has(ash::khr::cooperative_matrix::NAME), has(FLOAT8));
        let has_derivatives = has(DERIVATIVES);
        let mut vulkan11 = vk::PhysicalDeviceVulkan11Features::default();
        let mut vulkan12 = vk::PhysicalDeviceVulkan12Features::default();
        let mut vulkan13 = vk::PhysicalDeviceVulkan13Features::default();
        let mut matrices = vk::PhysicalDeviceCooperativeMatrixFeaturesKHR::default();
        let mut floats = Float8Features::default();
        let mut derivatives = vk::PhysicalDeviceComputeShaderDerivativesFeaturesNV::default();
        let mut query = vk::PhysicalDeviceFeatures2::default()
            .push_next(&mut vulkan11)
            .push_next(&mut vulkan12)
            .push_next(&mut vulkan13);
        if has_matrices {
            query = query.push_next(&mut matrices);
        }
        if has_floats {
            query = query.push_next(&mut floats);
        }
        if has_derivatives {
            query = query.push_next(&mut derivatives);
        }
        unsafe { instance.get_physical_device_features2(physical, &mut query) };
        let on = |value: vk::Bool32| value == vk::TRUE;
        Ok(Self {
            half_buffers: on(vulkan11.storage_buffer16_bit_access),
            bytes: on(vulkan12.shader_int8),
            byte_buffers: on(vulkan12.storage_buffer8_bit_access),
            mixed_buffers: on(vulkan12.shader_storage_buffer_array_non_uniform_indexing),
            memory_model: on(vulkan12.vulkan_memory_model),
            device_memory_model: on(vulkan12.vulkan_memory_model_device_scope),
            dot_product: on(vulkan13.shader_integer_dot_product),
            group_sizes: on(vulkan13.subgroup_size_control),
            full_groups: on(vulkan13.compute_full_subgroups),
            matrices: on(matrices.cooperative_matrix),
            small_floats: on(floats.scalars),
            small_float_matrices: on(floats.matrices),
            line_derivatives: on(derivatives.compute_derivative_group_linear),
            quad_derivatives: on(derivatives.compute_derivative_group_quads),
        })
    }
}

#[cfg(all(test, feature = "upscalers", windows))]
mod tests {
    use super::*;

    #[test]
    fn a_missing_library_is_an_error_with_its_path() {
        let error = open("gpu.fsr", Path::new("nowhere/missing.dll")).unwrap_err();
        assert!(error.to_string().contains("missing.dll"));
    }

    #[test]
    fn float8_features_match_the_vulkan_header() {
        assert_eq!(size_of::<Float8Features>(), 24);
    }
}
