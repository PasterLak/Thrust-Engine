use crate::commands::Commands;
use crate::context::Context;
use crate::device::Gpu;
use crate::resources::{ImageId, color_range};
use ash::vk;
use std::ffi::{CStr, c_char, c_void};
use std::path::Path;
use std::ptr::{null, null_mut};
use thrust_core::math::Mat4;
use thrust_core::{Error, Result};

pub(crate) type Status = u32;

pub(crate) const VERSION: u32 = 0x15;
const PROJECT: &CStr = c"6f1f5c52-7f0a-4b7e-9d0e-2b1f4c8a7d11";
const SUPER_SAMPLING: u32 = 1;
const RAY_RECONSTRUCTION: u32 = 13;
const MAX_SOURCES: usize = 7;
const EYES: usize = 2;
const USUAL_MODEL: u32 = 0;
const LIGHT_MODEL: u32 = 5;
const MODEL_HINTS: [&CStr; 4] = [
    c"DLSS.Hint.Render.Preset.DLAA",
    c"DLSS.Hint.Render.Preset.Quality",
    c"DLSS.Hint.Render.Preset.Balanced",
    c"DLSS.Hint.Render.Preset.Performance",
];
pub(crate) const SUCCESS: Status = 1;
const HDR: i32 = 1;
const LOW_RESOLUTION_MOTION: i32 = 1 << 1;
const INVERTED_DEPTH: i32 = 1 << 3;
const AUTOMATIC_EXPOSURE: i32 = 1 << 6;
pub(crate) const EXTENSIONS: [&CStr; 3] = [
    c"VK_NVX_binary_import",
    c"VK_NVX_image_view_handle",
    c"VK_KHR_push_descriptor",
];

#[repr(C)]
struct Paths {
    list: *const *const u16,
    count: u32,
}

#[repr(C)]
struct CommonInfo {
    paths: Paths,
    internal: *mut c_void,
    log: *const c_void,
    log_level: u32,
    only_callback: bool,
}

#[repr(C)]
struct ImageInfo {
    view: vk::ImageView,
    image: vk::Image,
    range: vk::ImageSubresourceRange,
    format: vk::Format,
    width: u32,
    height: u32,
}

#[repr(C)]
pub(crate) struct ImageResource {
    info: ImageInfo,
    kind: u32,
    writable: bool,
}

type Loader = *const c_void;

unsafe extern "C" {
    fn NVSDK_NGX_VULKAN_Init_with_ProjectID(
        project: *const c_char,
        engine: u32,
        engine_version: *const c_char,
        data_path: *const u16,
        instance: vk::Instance,
        physical: vk::PhysicalDevice,
        device: vk::Device,
        instance_loader: Loader,
        device_loader: Loader,
        info: *const CommonInfo,
        version: u32,
    ) -> Status;
    fn NVSDK_NGX_VULKAN_Shutdown1(device: vk::Device) -> Status;
    fn NVSDK_NGX_VULKAN_GetCapabilityParameters(parameters: *mut *mut c_void) -> Status;
    fn NVSDK_NGX_VULKAN_AllocateParameters(parameters: *mut *mut c_void) -> Status;
    fn NVSDK_NGX_VULKAN_DestroyParameters(parameters: *mut c_void) -> Status;
    fn NVSDK_NGX_VULKAN_CreateFeature1(
        device: vk::Device,
        commands: vk::CommandBuffer,
        feature: u32,
        parameters: *mut c_void,
        handle: *mut *mut c_void,
    ) -> Status;
    fn NVSDK_NGX_VULKAN_ReleaseFeature(handle: *mut c_void) -> Status;
    fn NVSDK_NGX_VULKAN_EvaluateFeature_C(
        commands: vk::CommandBuffer,
        handle: *const c_void,
        parameters: *const c_void,
        progress: *const c_void,
    ) -> Status;
    fn NVSDK_NGX_Parameter_SetUI(parameters: *mut c_void, name: *const c_char, value: u32);
    fn NVSDK_NGX_Parameter_SetI(parameters: *mut c_void, name: *const c_char, value: i32);
    fn NVSDK_NGX_Parameter_SetF(parameters: *mut c_void, name: *const c_char, value: f32);
    fn NVSDK_NGX_Parameter_SetVoidPointer(parameters: *mut c_void, name: *const c_char, value: *mut c_void);
    fn NVSDK_NGX_Parameter_GetI(parameters: *mut c_void, name: *const c_char, value: *mut i32) -> Status;
    fn NVSDK_NGX_Parameter_GetUI(parameters: *mut c_void, name: *const c_char, value: *mut u32) -> Status;
    fn NVSDK_NGX_Parameter_GetVoidPointer(
        parameters: *mut c_void,
        name: *const c_char,
        value: *mut *mut c_void,
    ) -> Status;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DlssMode {
    Performance = 0,
    Balanced = 1,
    Quality = 2,
    Native = 5,
}

pub struct DlssGuides {
    pub diffuse: ImageId,
    pub specular: ImageId,
    pub normals: ImageId,
    pub hit_distance: ImageId,
    pub world_to_view: Mat4,
    pub view_to_clip: Mat4,
}

pub struct DlssInputs {
    pub color: ImageId,
    pub depth: ImageId,
    pub motion: ImageId,
    pub output: ImageId,
    pub size: [u32; 2],
    pub jitter: [f32; 2],
    pub milliseconds: f32,
    pub reset: bool,
    pub eye: usize,
    pub guides: Option<DlssGuides>,
}

#[derive(Clone, Copy)]
struct Made {
    mode: DlssMode,
    size: [u32; 2],
    output: [u32; 2],
    reconstruct: bool,
    model: u32,
}

pub(crate) struct Dlss {
    parameters: *mut c_void,
    features: [*mut c_void; EYES],
    made: Option<Made>,
}

pub(crate) fn wide(text: &Path) -> Vec<u16> {
    text.to_string_lossy().encode_utf16().chain([0]).collect()
}

pub(crate) fn check(action: &str, status: Status) -> Result<()> {
    if status == SUCCESS {
        return Ok(());
    }
    Err(Error::new("gpu.dlss", format!("{action}: {status:#010x}")))
}

pub(crate) fn allocate_parameters() -> Result<*mut c_void> {
    let mut parameters = null_mut();
    check("allocate", unsafe {
        NVSDK_NGX_VULKAN_AllocateParameters(&mut parameters)
    })?;
    Ok(parameters)
}

pub(crate) fn free_parameters(parameters: *mut c_void) {
    if !parameters.is_null() {
        unsafe { NVSDK_NGX_VULKAN_DestroyParameters(parameters) };
    }
}

pub(crate) fn set_unsigned(parameters: *mut c_void, name: &CStr, value: u32) {
    unsafe { NVSDK_NGX_Parameter_SetUI(parameters, name.as_ptr(), value) };
}

pub(crate) fn set_float(parameters: *mut c_void, name: &CStr, value: f32) {
    unsafe { NVSDK_NGX_Parameter_SetF(parameters, name.as_ptr(), value) };
}

pub(crate) fn set_pointer(parameters: *mut c_void, name: &CStr, value: *mut c_void) {
    unsafe { NVSDK_NGX_Parameter_SetVoidPointer(parameters, name.as_ptr(), value) };
}

impl ImageResource {
    pub fn new(gpu: &Gpu, id: ImageId, writable: bool) -> Self {
        let image = &gpu.images[id.0 as usize];
        Self {
            info: ImageInfo {
                view: image.storage_view,
                image: image.raw,
                range: color_range(0, 1),
                format: image.desc.format.raw(),
                width: image.desc.width,
                height: image.desc.height,
            },
            kind: 0,
            writable,
        }
    }
}

impl Dlss {
    fn new(context: &Context, library: &Path) -> Result<Self> {
        let data = wide(&std::env::temp_dir());
        let folder = wide(library);
        let list = [folder.as_ptr()];
        let info = CommonInfo {
            paths: Paths {
                list: list.as_ptr(),
                count: 1,
            },
            internal: null_mut(),
            log: null(),
            log_level: 0,
            only_callback: false,
        };
        let status = unsafe {
            NVSDK_NGX_VULKAN_Init_with_ProjectID(
                PROJECT.as_ptr(),
                0,
                c"0.1".as_ptr(),
                data.as_ptr(),
                context.instance.handle(),
                context.physical,
                context.device.handle(),
                context.entry.static_fn().get_instance_proc_addr as Loader,
                context.instance.fp_v1_0().get_device_proc_addr as Loader,
                &info,
                VERSION,
            )
        };
        check("start", status)?;
        let mut dlss = Self {
            parameters: null_mut(),
            features: [null_mut(); EYES],
            made: None,
        };
        let mut supported = 0;
        let outcome = unsafe {
            check(
                "parameters",
                NVSDK_NGX_VULKAN_GetCapabilityParameters(&mut dlss.parameters),
            )
            .and_then(|()| {
                let name = c"SuperSampling.Available".as_ptr();
                check(
                    "support",
                    NVSDK_NGX_Parameter_GetI(dlss.parameters, name, &mut supported),
                )
            })
        };
        if outcome.is_ok() && supported != 0 {
            return Ok(dlss);
        }
        dlss.destroy(context);
        outcome?;
        Err(Error::new("gpu.dlss", "super resolution is not available here"))
    }

    fn unsigned(&self, name: &CStr, value: u32) {
        set_unsigned(self.parameters, name, value);
    }

    fn signed(&self, name: &CStr, value: i32) {
        unsafe { NVSDK_NGX_Parameter_SetI(self.parameters, name.as_ptr(), value) };
    }

    fn float(&self, name: &CStr, value: f32) {
        set_float(self.parameters, name, value);
    }

    fn render_size(&self, mode: DlssMode, output: [u32; 2], reconstruct: bool) -> Result<[u32; 2]> {
        self.unsigned(c"Width", output[0]);
        self.unsigned(c"Height", output[1]);
        self.signed(c"PerfQualityValue", mode as i32);
        self.signed(c"RTXValue", 0);
        let mut callback = null_mut();
        let name = if reconstruct {
            c"DLSSDOptimalSettingsCallback"
        } else {
            c"DLSSOptimalSettingsCallback"
        };
        unsafe { NVSDK_NGX_Parameter_GetVoidPointer(self.parameters, name.as_ptr(), &mut callback) };
        if callback.is_null() {
            return Err(Error::new("gpu.dlss", "the library is out of date"));
        }
        let mut size = [0; 2];
        unsafe {
            let callback: unsafe extern "C" fn(*mut c_void) -> Status = std::mem::transmute(callback);
            check("settings", callback(self.parameters))?;
            NVSDK_NGX_Parameter_GetUI(self.parameters, c"OutWidth".as_ptr(), &mut size[0]);
            NVSDK_NGX_Parameter_GetUI(self.parameters, c"OutHeight".as_ptr(), &mut size[1]);
        }
        if size.contains(&0) {
            return Err(Error::new("gpu.dlss", "this mode is not available"));
        }
        Ok(size)
    }

    fn release_features(&mut self) {
        self.made = None;
        for feature in &mut self.features {
            if !feature.is_null() {
                unsafe { NVSDK_NGX_VULKAN_ReleaseFeature(*feature) };
                *feature = null_mut();
            }
        }
    }

    pub fn destroy(mut self, context: &Context) {
        self.release_features();
        unsafe {
            if !self.parameters.is_null() {
                NVSDK_NGX_VULKAN_DestroyParameters(self.parameters);
            }
            NVSDK_NGX_VULKAN_Shutdown1(context.device.handle());
        }
    }
}

impl Gpu {
    pub fn start_dlss(&mut self, library: &Path) -> Result<()> {
        if self.dlss.is_none() {
            if !self.context.dlss_ready {
                return Err(Error::new("gpu.dlss", "the driver lacks required extensions"));
            }
            self.dlss = Some(Dlss::new(&self.context, library)?);
        }
        Ok(())
    }

    pub fn configure_dlss(
        &mut self,
        mode: DlssMode,
        output: [u32; 2],
        reconstruct: bool,
    ) -> Result<[u32; 2]> {
        self.wait_idle()?;
        let mut dlss = self
            .dlss
            .take()
            .ok_or_else(|| Error::new("gpu.dlss", "not started"))?;
        dlss.release_features();
        let made = dlss.render_size(mode, output, reconstruct).and_then(|size| {
            let wanted = Made {
                mode,
                size,
                output,
                reconstruct,
                model: USUAL_MODEL,
            };
            self.create_feature(&mut dlss, &wanted, 0)?;
            dlss.made = Some(wanted);
            Ok(size)
        });
        self.dlss = Some(dlss);
        made
    }

    pub fn ready_dlss_for_two_eyes(&mut self) -> Result<()> {
        let missing = |dlss: &Dlss| dlss.features[1].is_null().then_some(dlss.made).flatten();
        let Some(made) = self.dlss.as_ref().and_then(missing) else {
            return Ok(());
        };
        self.wait_idle()?;
        let Some(mut dlss) = self.dlss.take() else {
            return Ok(());
        };
        dlss.release_features();
        let light = Made {
            model: LIGHT_MODEL,
            ..made
        };
        let outcome = (0..EYES).try_for_each(|eye| self.create_feature(&mut dlss, &light, eye));
        dlss.made = Some(light);
        self.dlss = Some(dlss);
        outcome
    }

    fn create_feature(&self, dlss: &mut Dlss, made: &Made, eye: usize) -> Result<()> {
        let Made {
            mode,
            size,
            output,
            reconstruct,
            model,
        } = *made;
        for name in MODEL_HINTS {
            dlss.unsigned(name, model);
        }
        for (name, value) in [
            (c"CreationNodeMask", 1),
            (c"VisibilityNodeMask", 1),
            (c"Width", size[0]),
            (c"Height", size[1]),
            (c"OutWidth", output[0]),
            (c"OutHeight", output[1]),
        ] {
            dlss.unsigned(name, value);
        }
        dlss.signed(c"PerfQualityValue", mode as i32);
        let flags = HDR
            | LOW_RESOLUTION_MOTION
            | if reconstruct {
                0
            } else {
                INVERTED_DEPTH | AUTOMATIC_EXPOSURE
            };
        dlss.signed(c"DLSS.Denoise.Mode", i32::from(reconstruct));
        dlss.unsigned(c"DLSS.Roughness.Mode", u32::from(reconstruct));
        dlss.unsigned(c"DLSS.Use.HW.Depth", 0);
        dlss.signed(c"DLSS.Feature.Create.Flags", flags);
        dlss.signed(c"DLSS.Enable.Output.Subrects", 0);
        let mut status = SUCCESS;
        self.submit_once(|device, commands| {
            status = unsafe {
                NVSDK_NGX_VULKAN_CreateFeature1(
                    device.handle(),
                    commands,
                    if reconstruct {
                        RAY_RECONSTRUCTION
                    } else {
                        SUPER_SAMPLING
                    },
                    dlss.parameters,
                    &mut dlss.features[eye],
                )
            };
        })?;
        check("create", status)
    }
}

impl Commands<'_> {
    pub fn dlss(&mut self, inputs: &DlssInputs) -> Result<()> {
        const NAMES: [&CStr; MAX_SOURCES] = [
            c"Color",
            c"Depth",
            c"MotionVectors",
            c"DLSS.Input.DiffuseAlbedo",
            c"DLSS.Input.SpecularAlbedo",
            c"GBuffer.Normals",
            c"DLSSD.SpecularHitDistance",
        ];
        let mut sources = [inputs.color; MAX_SOURCES];
        sources[1..3].copy_from_slice(&[inputs.depth, inputs.motion]);
        let mut matrices = None;
        let mut count = 3;
        if let Some(guides) = &inputs.guides {
            let extra = [
                guides.diffuse,
                guides.specular,
                guides.normals,
                guides.hit_distance,
            ];
            sources[count..].copy_from_slice(&extra);
            matrices = Some([guides.world_to_view, guides.view_to_clip]);
            count = MAX_SOURCES;
        }
        let used = &sources[..count];
        let gpu = &*self.gpu;
        let Some(dlss) = &gpu.dlss else {
            return Err(Error::new("gpu.dlss", "not started"));
        };
        let feature = dlss.features.get(inputs.eye).copied().unwrap_or(null_mut());
        if feature.is_null() {
            return Err(Error::new("gpu.dlss", "this eye has no history"));
        }
        let mut images = sources.map(|id| ImageResource::new(gpu, id, false));
        let mut output = ImageResource::new(gpu, inputs.output, true);
        for (index, (name, image)) in NAMES.into_iter().zip(&mut images).enumerate() {
            let pointer = if index < count {
                std::ptr::from_mut(image).cast()
            } else {
                null_mut()
            };
            set_pointer(dlss.parameters, name, pointer);
        }
        set_pointer(dlss.parameters, c"Output", std::ptr::from_mut(&mut output).cast());
        for (index, name) in [c"WorldToViewMatrix", c"ViewToClipMatrix"]
            .into_iter()
            .enumerate()
        {
            let pointer = matrices
                .as_mut()
                .map_or(null_mut(), |pair| std::ptr::from_mut(&mut pair[index]).cast());
            set_pointer(dlss.parameters, name, pointer);
        }
        for (name, value) in [
            (c"Jitter.Offset.X", inputs.jitter[0]),
            (c"Jitter.Offset.Y", inputs.jitter[1]),
            (c"MV.Scale.X", inputs.size[0] as f32),
            (c"MV.Scale.Y", inputs.size[1] as f32),
            (c"FrameTimeDeltaInMsec", inputs.milliseconds),
            (c"DLSS.Pre.Exposure", 1.0),
            (c"DLSS.Exposure.Scale", 1.0),
        ] {
            dlss.float(name, value);
        }
        dlss.signed(c"Reset", i32::from(inputs.reset));
        dlss.unsigned(c"DLSS.Render.Subrect.Dimensions.Width", inputs.size[0]);
        dlss.unsigned(c"DLSS.Render.Subrect.Dimensions.Height", inputs.size[1]);
        self.convert(
            used,
            vk::ImageLayout::GENERAL,
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
        );
        let mut status = SUCCESS;
        self.timed("dlss", |_, raw| {
            status = unsafe { NVSDK_NGX_VULKAN_EvaluateFeature_C(raw, feature, dlss.parameters, null()) };
        });
        self.convert(
            used,
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
            vk::ImageLayout::GENERAL,
        );
        self.bind_resources();
        check("evaluate", status)
    }
}
