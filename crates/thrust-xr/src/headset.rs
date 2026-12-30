use crate::drawing::Apart;
use crate::profiles::ask_for_controllers;
use crate::session::Session;
use crate::{failed, runtime};
use openxr as xr;
use std::ffi::c_void;
use std::mem::transmute;
use thrust_core::{Error, Result};
use thrust_gpu::{DeviceHost, Gpu, GpuConfig};

type Loader = xr::sys::platform::VkGetInstanceProcAddr;

const VULKAN: xr::Version = xr::Version::new(1, 3, 0);

pub struct Headset {
    pub(crate) instance: xr::Instance,
    pub(crate) system: xr::SystemId,
    pub(crate) blend: xr::EnvironmentBlendMode,
    pub(crate) eye_size: [u32; 2],
    name: String,
}

impl Headset {
    pub fn find(application: &str) -> Result<Self> {
        let entry = runtime::connect()?;
        let no_runtime = |result: xr::sys::Result| {
            Error::new(
                "xr.no_runtime",
                format!("no OpenXR runtime answers, start or install one: {result}"),
            )
        };
        let offered = entry.enumerate_extensions().map_err(no_runtime)?;
        let mut extensions = xr::ExtensionSet::default();
        extensions.khr_vulkan_enable2 = offered.khr_vulkan_enable2;
        extensions.khr_opengl_enable = offered.khr_opengl_enable;
        extensions.khr_visibility_mask = offered.khr_visibility_mask;
        extensions.fb_display_refresh_rate = offered.fb_display_refresh_rate;
        extensions.ext_hand_tracking = offered.ext_hand_tracking;
        extensions.ext_hand_tracking_data_source =
            offered.ext_hand_tracking && offered.ext_hand_tracking_data_source;
        ask_for_controllers(&offered, &mut extensions);
        let info = xr::ApplicationInfo {
            application_name: application,
            application_version: 0,
            engine_name: "ThrustEngine",
            engine_version: 0,
            api_version: xr::Version::new(1, 0, 0),
        };
        let instance = entry
            .create_instance(&info, &extensions, &[], &())
            .map_err(no_runtime)?;
        let properties = instance.properties().map_err(failed("runtime name"))?;
        let system =
            instance
                .system(xr::FormFactor::HEAD_MOUNTED_DISPLAY)
                .map_err(|result| match result {
                    xr::sys::Result::ERROR_FORM_FACTOR_UNAVAILABLE
                    | xr::sys::Result::ERROR_FORM_FACTOR_UNSUPPORTED => Error::new(
                        "xr.no_headset",
                        format!("{} runs, but no headset is connected", properties.runtime_name),
                    ),
                    other => failed("find a headset")(other),
                })?;
        let stereo = xr::ViewConfigurationType::PRIMARY_STEREO;
        let views = instance
            .enumerate_view_configuration_views(system, stereo)
            .map_err(failed("eye sizes"))?;
        let [left, right] = views[..] else {
            return Err(Error::new("xr.views", "the headset does not have two views"));
        };
        let blend = instance
            .enumerate_environment_blend_modes(system, stereo)
            .map_err(failed("blend modes"))?;
        let device = instance
            .system_properties(system)
            .map_err(failed("headset name"))?;
        Ok(Self {
            name: format!("{} on {}", device.system_name, properties.runtime_name),
            blend: blend.first().copied().unwrap_or(xr::EnvironmentBlendMode::OPAQUE),
            eye_size: [
                left.recommended_image_rect_width
                    .max(right.recommended_image_rect_width),
                left.recommended_image_rect_height
                    .max(right.recommended_image_rect_height),
            ],
            instance,
            system,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn eye_size(&self) -> [u32; 2] {
        self.eye_size
    }

    pub fn start(self, config: GpuConfig) -> Result<Session> {
        Session::new(self, config)
    }

    pub fn make_gpu(&mut self, config: GpuConfig) -> Result<Gpu> {
        self.check_vulkan()?;
        Gpu::hosted(config, self)
    }

    pub fn start_apart(self, gpu: &Gpu) -> Result<Session<Apart>> {
        Session::apart(self, gpu)
    }

    pub(crate) fn check_vulkan(&self) -> Result<()> {
        if self.instance.exts().khr_vulkan_enable2.is_none() {
            return Err(Error::new(
                "xr.vulkan",
                "the OpenXR runtime does not offer XR_KHR_vulkan_enable2",
            ));
        }
        let needs = self
            .instance
            .graphics_requirements::<xr::Vulkan>(self.system)
            .map_err(failed("Vulkan version"))?;
        if VULKAN < needs.min_api_version_supported {
            return Err(Error::new(
                "xr.vulkan",
                format!(
                    "{} needs Vulkan {}, the engine uses {VULKAN}",
                    self.name, needs.min_api_version_supported
                ),
            ));
        }
        Ok(())
    }
}

fn created(
    outcome: xr::Result<std::result::Result<*const c_void, i32>>,
    what: &'static str,
) -> Result<*const c_void> {
    outcome
        .map_err(failed(what))?
        .map_err(|code| Error::new("gpu.vulkan", format!("{what}: {code}")))
}

unsafe impl DeviceHost for Headset {
    unsafe fn create_instance(
        &mut self,
        loader: *const c_void,
        info: *const c_void,
    ) -> Result<*const c_void> {
        let outcome = unsafe {
            self.instance.create_vulkan_instance(
                self.system,
                transmute::<*const c_void, Loader>(loader),
                info.cast(),
            )
        };
        created(outcome, "create instance")
    }

    unsafe fn physical_device(&mut self, instance: *const c_void) -> Result<*const c_void> {
        unsafe { self.instance.vulkan_graphics_device(self.system, instance) }
            .map_err(failed("find the GPU of the headset"))
    }

    unsafe fn create_device(
        &mut self,
        loader: *const c_void,
        physical: *const c_void,
        info: *const c_void,
    ) -> Result<*const c_void> {
        let outcome = unsafe {
            self.instance.create_vulkan_device(
                self.system,
                transmute::<*const c_void, Loader>(loader),
                physical,
                info.cast(),
            )
        };
        created(outcome, "create device")
    }
}
