use crate::commands::{Commands, Resource};
use crate::device::Gpu;
use crate::dlss::{self, ImageResource, SUCCESS, Status, wide};
use crate::resources::ImageId;
use ash::vk::{self, Handle};
use std::ffi::{CStr, c_void};
use std::path::Path;
use std::ptr::null_mut;
use thrust_core::{Error, Result};

const APPLICATION: usize = 0x0876_232C;
const NEURAL_RENDERING: usize = 18;

type Relay = unsafe extern "C" fn(*const c_void, *const [usize; 9]) -> Status;

pub struct NeuralInputs {
    pub color: ImageId,
    pub motion: ImageId,
    pub output: ImageId,
    pub size: [u32; 2],
    pub strength: f32,
    pub style: u32,
    pub reset: bool,
}

pub(crate) struct Neural {
    relay: Relay,
    create: *const c_void,
    evaluate: *const c_void,
    release: *const c_void,
    shutdown: *const c_void,
    parameters: *mut c_void,
    feature: *mut c_void,
    _runtime: libloading::Library,
    _host: libloading::Library,
}

fn address(library: &libloading::Library, name: &CStr) -> Result<*const c_void> {
    let symbol = unsafe { library.get::<*const c_void>(name.to_bytes_with_nul()) };
    symbol
        .map(|symbol| *symbol)
        .map_err(|error| Error::new("gpu.neural", error.to_string()))
}

fn open(path: &Path) -> Result<libloading::Library> {
    unsafe { libloading::Library::new(path) }
        .map_err(|error| Error::new("gpu.neural", format!("{}: {error}", path.display())))
}

impl Neural {
    fn new(gpu: &Gpu, folder: &Path) -> Result<Self> {
        let host = open(&folder.join("nvngx.dll"))?;
        let runtime = open(&folder.join("nvngx_dlssnr.dll"))?;
        let relay = unsafe { std::mem::transmute::<*const c_void, Relay>(address(&host, c"relay")?) };
        let start = address(&runtime, c"NVSDK_NGX_VULKAN_Init_Ext2")?;
        let mut neural = Self {
            relay,
            create: address(&runtime, c"NVSDK_NGX_VULKAN_CreateFeature1")?,
            evaluate: address(&runtime, c"NVSDK_NGX_VULKAN_EvaluateFeature")?,
            release: address(&runtime, c"NVSDK_NGX_VULKAN_ReleaseFeature")?,
            shutdown: address(&runtime, c"NVSDK_NGX_VULKAN_Shutdown1")?,
            parameters: null_mut(),
            feature: null_mut(),
            _runtime: runtime,
            _host: host,
        };
        let context = &gpu.context;
        let data = wide(&std::env::temp_dir());
        let status = neural.call(
            start,
            [
                APPLICATION,
                data.as_ptr() as usize,
                context.instance.handle().as_raw() as usize,
                context.physical.as_raw() as usize,
                context.device.handle().as_raw() as usize,
                context.entry.static_fn().get_instance_proc_addr as usize,
                context.instance.fp_v1_0().get_device_proc_addr as usize,
                dlss::VERSION as usize,
                0,
            ],
        );
        dlss::check("start neural rendering", status)?;
        neural.parameters = dlss::allocate_parameters()?;
        Ok(neural)
    }

    fn call(&self, function: *const c_void, arguments: [usize; 9]) -> Status {
        unsafe { (self.relay)(function, &arguments) }
    }

    fn release_feature(&mut self) {
        if !self.feature.is_null() {
            self.call(self.release, [self.feature as usize, 0, 0, 0, 0, 0, 0, 0, 0]);
            self.feature = null_mut();
        }
    }

    pub fn destroy(mut self, gpu: &Gpu) {
        self.release_feature();
        dlss::free_parameters(self.parameters);
        let device = gpu.context.device.handle().as_raw() as usize;
        self.call(self.shutdown, [device, 0, 0, 0, 0, 0, 0, 0, 0]);
    }

    fn describe(&self, [width, height]: [u32; 2]) {
        for name in [
            c"Width",
            c"OutWidth",
            c"DLSSNR.Width",
            c"DLSSNR.InputWidth",
            c"DLSSNR.OutputWidth",
            c"DLSSNR.ColorSubrectWidth",
            c"DLSSNR.MVecSubrectWidth",
            c"DLSSNR.OutputSubrectWidth",
        ] {
            dlss::set_unsigned(self.parameters, name, width);
        }
        for name in [
            c"Height",
            c"OutHeight",
            c"DLSSNR.Height",
            c"DLSSNR.InputHeight",
            c"DLSSNR.OutputHeight",
            c"DLSSNR.ColorSubrectHeight",
            c"DLSSNR.MVecSubrectHeight",
            c"DLSSNR.OutputSubrectHeight",
        ] {
            dlss::set_unsigned(self.parameters, name, height);
        }
        for name in [
            c"DLSSNR.ColorSubrectBaseX",
            c"DLSSNR.ColorSubrectBaseY",
            c"DLSSNR.MVecSubrectBaseX",
            c"DLSSNR.MVecSubrectBaseY",
            c"DLSSNR.OutputSubrectBaseX",
            c"DLSSNR.OutputSubrectBaseY",
            c"DLSSNR.Hint.Render.Preset",
            c"PerfQualityValue",
            c"DLSS.Feature.Create.Flags",
        ] {
            dlss::set_unsigned(self.parameters, name, 0);
        }
        for name in [c"CreationNodeMask", c"VisibilityNodeMask", c"DLSSNR.Enabled"] {
            dlss::set_unsigned(self.parameters, name, 1);
        }
        for name in [
            c"DLSSNR.ScalingRatio",
            c"DLSSNR.MVecScaleX",
            c"DLSSNR.MVecScaleY",
            c"DLSSNR.LocalToneStrength",
            c"DLSSNR.LocalStructureStrength",
        ] {
            dlss::set_float(self.parameters, name, 1.0);
        }
    }
}

impl Gpu {
    pub fn configure_neural(&mut self, folder: &Path, size: [u32; 2]) -> Result<()> {
        self.wait_idle()?;
        let mut neural = match self.neural.take() {
            Some(neural) => neural,
            None => Neural::new(self, folder)?,
        };
        neural.release_feature();
        neural.describe(size);
        let mut status = SUCCESS;
        let created = self.submit_once(|device, commands| {
            let feature = &raw mut neural.feature as usize;
            status = neural.call(
                neural.create,
                [
                    device.handle().as_raw() as usize,
                    commands.as_raw() as usize,
                    NEURAL_RENDERING,
                    neural.parameters as usize,
                    feature,
                    0,
                    0,
                    0,
                    0,
                ],
            );
        });
        self.neural = Some(neural);
        created?;
        dlss::check("create neural rendering", status)
    }
}

impl Commands<'_> {
    pub fn neural(&mut self, inputs: &NeuralInputs) -> Result<()> {
        let sources = [inputs.color, inputs.motion];
        self.synchronize(&sources.map(Resource::Image), &[Resource::Image(inputs.output)]);
        let gpu = &*self.gpu;
        let Some(neural) = &gpu.neural else {
            return Err(Error::new("gpu.neural", "not started"));
        };
        let mut images = [
            ImageResource::new(gpu, inputs.color, false),
            ImageResource::new(gpu, inputs.motion, false),
            ImageResource::new(gpu, inputs.output, true),
        ];
        let names = [c"DLSSNR.Color", c"DLSSNR.MVec", c"DLSSNR.Output"];
        for (name, image) in names.into_iter().zip(&mut images) {
            dlss::set_pointer(neural.parameters, name, std::ptr::from_mut(image).cast());
        }
        neural.describe(inputs.size);
        dlss::set_float(neural.parameters, c"DLSSNR.Intensity", inputs.strength);
        dlss::set_unsigned(neural.parameters, c"DLSSNR.Style", inputs.style);
        dlss::set_unsigned(neural.parameters, c"DLSSNR.Reset", u32::from(inputs.reset));
        self.convert(
            &sources,
            vk::ImageLayout::GENERAL,
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
        );
        let mut status = SUCCESS;
        self.timed("neural", |_, raw| {
            status = neural.call(
                neural.evaluate,
                [
                    raw.as_raw() as usize,
                    neural.feature as usize,
                    neural.parameters as usize,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                ],
            );
        });
        self.convert(
            &sources,
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
            vk::ImageLayout::GENERAL,
        );
        self.bind_resources();
        dlss::check("evaluate neural rendering", status)
    }
}
