use crate::context::Context;
use crate::device::Gpu;
use crate::extras::{address, open, vendor_folder};
use crate::resources::{ImageId, color_range};
use crate::upscaler::{Provider, UpscalerInputs, UpscalerQuality, UpscalerVendor};
use ash::vk;
use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr::null_mut;
use std::sync::Arc;
use thrust_core::{Error, Result};

const CODE: &str = "gpu.xess";
const INVERTED_DEPTH: u32 = 1 << 1;
const AUTOMATIC_EXPOSURE: u32 = 1 << 8;

type Code = i32;
type Handled = *mut c_void;
type Names = *const *const c_char;
type InstanceNames = unsafe extern "C" fn(*mut u32, *mut Names, *mut u32) -> Code;
type DeviceNames = unsafe extern "C" fn(vk::Instance, vk::PhysicalDevice, *mut u32, *mut Names) -> Code;
type Features = unsafe extern "C" fn(vk::Instance, vk::PhysicalDevice, *mut *mut c_void) -> Code;
type Create = unsafe extern "C" fn(vk::Instance, vk::PhysicalDevice, vk::Device, *mut Handled) -> Code;
type Destroy = unsafe extern "C" fn(Handled) -> Code;
type Initialize = unsafe extern "C" fn(Handled, *const InitDesc) -> Code;
type Execute = unsafe extern "C" fn(Handled, vk::CommandBuffer, *const ExecuteDesc) -> Code;
type Sizes =
    unsafe extern "C" fn(Handled, *const [u32; 2], u32, *mut [u32; 2], *mut [u32; 2], *mut [u32; 2]) -> Code;
type Scale = unsafe extern "C" fn(Handled, f32, f32) -> Code;
type Version = unsafe extern "C" fn(*mut [u16; 4]) -> Code;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct View {
    view: vk::ImageView,
    image: vk::Image,
    range: vk::ImageSubresourceRange,
    format: vk::Format,
    size: [u32; 2],
}

#[repr(C)]
struct InitDesc {
    output: [u32; 2],
    quality: u32,
    flags: u32,
    creation_mask: u32,
    visible_mask: u32,
    buffer_heap: vk::DeviceMemory,
    buffer_offset: u64,
    texture_heap: vk::DeviceMemory,
    texture_offset: u64,
    cache: vk::PipelineCache,
}

#[repr(C)]
struct ExecuteDesc {
    color: View,
    motion: View,
    depth: View,
    exposure: View,
    responsive: View,
    output: View,
    jitter: [f32; 2],
    exposure_scale: f32,
    reset: u32,
    size: [u32; 2],
    places: [[u32; 2]; 6],
}

struct Library {
    instance_names: InstanceNames,
    device_names: DeviceNames,
    features: Features,
    create: Create,
    destroy: Destroy,
    initialize: Initialize,
    execute: Execute,
    sizes: Sizes,
    motion_scale: Scale,
    version: Version,
    _library: libloading::Library,
}

pub(crate) struct Requirements {
    library: Arc<Library>,
    instance: vk::Instance,
    physical: vk::PhysicalDevice,
    refusal: Option<Code>,
}

pub(crate) struct Xess {
    library: Arc<Library>,
    context: Handled,
    version: String,
}

fn check(action: &str, code: Code) -> Result<()> {
    if code >= 0 {
        return Ok(());
    }
    let reason = match code {
        -1 => "this device is not supported".to_owned(),
        -2 => "the driver is not supported".to_owned(),
        -5 => "out of video memory".to_owned(),
        _ => format!("code {code}"),
    };
    Err(Error::new(CODE, format!("{action}: {reason}")))
}

fn copied(names: Names, count: u32) -> Vec<CString> {
    (0..count as usize)
        .map(|index| unsafe { CStr::from_ptr(*names.add(index)) }.to_owned())
        .collect()
}

impl Library {
    fn load() -> Result<Self> {
        let library = open(CODE, &vendor_folder("xess", "xess")?.join("libxess.dll"))?;
        let find = |name| address(CODE, &library, name);
        type Raw = *const c_void;
        unsafe {
            Ok(Self {
                instance_names: std::mem::transmute::<Raw, InstanceNames>(find(
                    c"xessVKGetRequiredInstanceExtensions",
                )?),
                device_names: std::mem::transmute::<Raw, DeviceNames>(find(
                    c"xessVKGetRequiredDeviceExtensions",
                )?),
                features: std::mem::transmute::<Raw, Features>(find(c"xessVKGetRequiredDeviceFeatures")?),
                create: std::mem::transmute::<Raw, Create>(find(c"xessVKCreateContext")?),
                destroy: std::mem::transmute::<Raw, Destroy>(find(c"xessDestroyContext")?),
                initialize: std::mem::transmute::<Raw, Initialize>(find(c"xessVKInit")?),
                execute: std::mem::transmute::<Raw, Execute>(find(c"xessVKExecute")?),
                sizes: std::mem::transmute::<Raw, Sizes>(find(c"xessGetOptimalInputResolution")?),
                motion_scale: std::mem::transmute::<Raw, Scale>(find(c"xessSetVelocityScale")?),
                version: std::mem::transmute::<Raw, Version>(find(c"xessGetVersion")?),
                _library: library,
            })
        }
    }
}

impl Requirements {
    pub fn load() -> Result<(Self, Vec<CString>)> {
        let library = Library::load()?;
        let (mut count, mut names, mut api) = (0, std::ptr::null(), 0);
        check("instance", unsafe {
            (library.instance_names)(&mut count, &mut names, &mut api)
        })?;
        let requirements = Self {
            library: Arc::new(library),
            instance: vk::Instance::null(),
            physical: vk::PhysicalDevice::null(),
            refusal: None,
        };
        Ok((requirements, copied(names, count)))
    }

    pub fn examine(&mut self, instance: vk::Instance, physical: vk::PhysicalDevice) -> Vec<CString> {
        (self.instance, self.physical) = (instance, physical);
        let (mut count, mut names, mut chain) = (0, std::ptr::null(), null_mut());
        let code = unsafe {
            match (self.library.device_names)(instance, physical, &mut count, &mut names) {
                code if code < 0 => code,
                _ => (self.library.features)(instance, physical, &mut chain),
            }
        };
        if code < 0 {
            self.refusal = Some(code);
            return Vec::new();
        }
        copied(names, count)
    }

    pub fn extend(&self, chain: *const c_void) -> *const c_void {
        let mut extended = chain.cast_mut();
        if self.refusal.is_none() {
            unsafe { (self.library.features)(self.instance, self.physical, &mut extended) };
        }
        extended
    }
}

fn view(gpu: &Gpu, id: ImageId) -> View {
    let image = &gpu.images[id.0 as usize];
    View {
        view: image.storage_view,
        image: image.raw,
        range: color_range(0, 1),
        format: image.desc.format.raw(),
        size: [image.desc.width, image.desc.height],
    }
}

impl Xess {
    pub fn new(context: &Context) -> Result<Self> {
        let Some(requirements) = &context.extras.xess else {
            Library::load()?;
            return Err(Error::new(
                CODE,
                "the library was not there when the device was made",
            ));
        };
        check("device", requirements.refusal.unwrap_or(0))?;
        let library = requirements.library.clone();
        let mut version = [0; 4];
        check("version", unsafe { (library.version)(&mut version) })?;
        let mut xess = Self {
            library,
            context: null_mut(),
            version: format!("{}.{}.{}", version[0], version[1], version[2]),
        };
        check("create", unsafe {
            (xess.library.create)(
                context.instance.handle(),
                context.physical,
                context.device.handle(),
                &mut xess.context,
            )
        })?;
        Ok(xess)
    }
}

impl Provider for Xess {
    fn vendor(&self) -> UpscalerVendor {
        UpscalerVendor::Xess
    }

    fn version(&self) -> &str {
        &self.version
    }

    fn configure(&mut self, _: &Context, quality: UpscalerQuality, output: [u32; 2]) -> Result<[u32; 2]> {
        let quality = match quality {
            UpscalerQuality::Performance => 101,
            UpscalerQuality::Balanced => 102,
            UpscalerQuality::Quality => 103,
            UpscalerQuality::Native => 106,
        };
        let (mut size, mut least, mut most) = ([0; 2], [0; 2], [0; 2]);
        check("render size", unsafe {
            (self.library.sizes)(self.context, &output, quality, &mut size, &mut least, &mut most)
        })?;
        if size.contains(&0) {
            return Err(Error::new(CODE, "this mode is not available"));
        }
        let desc = InitDesc {
            output,
            quality,
            flags: INVERTED_DEPTH | AUTOMATIC_EXPOSURE,
            creation_mask: 0,
            visible_mask: 0,
            buffer_heap: vk::DeviceMemory::null(),
            buffer_offset: 0,
            texture_heap: vk::DeviceMemory::null(),
            texture_offset: 0,
            cache: vk::PipelineCache::null(),
        };
        check("start", unsafe { (self.library.initialize)(self.context, &desc) })?;
        let [width, height] = size.map(|side| side as f32);
        check("motion scale", unsafe {
            (self.library.motion_scale)(self.context, width, height)
        })?;
        Ok(size)
    }

    fn record(&self, gpu: &Gpu, commands: vk::CommandBuffer, inputs: &UpscalerInputs) -> Result<()> {
        let desc = ExecuteDesc {
            color: view(gpu, inputs.color),
            motion: view(gpu, inputs.motion),
            depth: view(gpu, inputs.depth),
            exposure: View::default(),
            responsive: View::default(),
            output: view(gpu, inputs.output),
            jitter: inputs.jitter,
            exposure_scale: 1.0,
            reset: inputs.reset.into(),
            size: inputs.size,
            places: [[0; 2]; 6],
        };
        check("upscale", unsafe {
            (self.library.execute)(self.context, commands, &desc)
        })
    }
}

impl Drop for Xess {
    fn drop(&mut self) {
        if !self.context.is_null() {
            unsafe { (self.library.destroy)(self.context) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_match_the_header_of_the_sdk() {
        assert_eq!(size_of::<View>(), 48);
        assert_eq!(size_of::<InitDesc>(), 64);
        assert_eq!(size_of::<ExecuteDesc>(), 360);
    }
}
