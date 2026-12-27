use crate::context::Context;
use crate::device::Gpu;
use crate::extras::{address, open, vendor_folder};
use crate::resources::ImageId;
use crate::upscaler::{Provider, UpscalerInputs, UpscalerQuality, UpscalerVendor};
use ash::vk;
use std::ffi::{CStr, c_char, c_void};
use std::ptr::{from_mut, null, null_mut};
use thrust_core::{Error, Result};

type Code = u32;
type Create = unsafe extern "C" fn(*mut Handled, *mut Header, *const c_void) -> Code;
type Destroy = unsafe extern "C" fn(*mut Handled, *const c_void) -> Code;
type Query = unsafe extern "C" fn(*mut Handled, *mut Header) -> Code;
type Dispatch = unsafe extern "C" fn(*mut Handled, *const Header) -> Code;
type Handled = *mut c_void;

const UPSCALE: u64 = 0x0001_0000;
const DISPATCH: u64 = UPSCALE | 1;
const RENDER_SIZE: u64 = UPSCALE | 3;
const API_VERSION: u64 = UPSCALE | 0xb;
const VULKAN: u64 = 0x0100_0003;
const VERSIONS: u64 = 4;
const PROVIDER_VERSION: u64 = 6;
const BUILT_AGAINST: u32 = (4 << 22) | (1 << 12) | 2;
const HDR: u32 = 1;
const INVERTED_DEPTH: u32 = 1 << 3;
const INFINITE_DEPTH: u32 = 1 << 4;
const AUTOMATIC_EXPOSURE: u32 = 1 << 5;
const FLAGS: u32 = HDR | INVERTED_DEPTH | INFINITE_DEPTH | AUTOMATIC_EXPOSURE;
const TEXTURE_2D: u32 = 2;
const WRITABLE: u32 = 1 << 1;
const STATE_WRITTEN: u32 = 1 << 1;
const STATE_READ: u32 = 1 << 2;

#[repr(C)]
struct Header {
    kind: u64,
    next: *mut Self,
}

#[repr(C)]
struct DeviceContext {
    device: vk::Device,
    physical: vk::PhysicalDevice,
    loader: *const c_void,
}

#[repr(C)]
struct BackendDesc {
    header: Header,
    device: DeviceContext,
}

#[repr(C)]
struct VersionDesc {
    header: Header,
    version: u32,
}

#[repr(C)]
struct CreateDesc {
    header: Header,
    flags: u32,
    render: [u32; 2],
    output: [u32; 2],
    message: *const c_void,
}

#[repr(C)]
struct SizeQuery {
    header: Header,
    output: [u32; 2],
    quality: u32,
    width: *mut u32,
    height: *mut u32,
}

#[repr(C)]
struct VersionsQuery {
    header: Header,
    effect: u64,
    device: *mut c_void,
    count: *mut u64,
    ids: *mut u64,
    names: *mut *const c_char,
}

#[repr(C)]
struct ProviderQuery {
    header: Header,
    id: u64,
    name: *const c_char,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Resource {
    image: vk::Image,
    kind: u32,
    format: u32,
    size: [u32; 2],
    depth: u32,
    mips: u32,
    flags: u32,
    usage: u32,
    state: u32,
}

#[repr(C)]
struct DispatchDesc {
    header: Header,
    commands: vk::CommandBuffer,
    color: Resource,
    depth: Resource,
    motion: Resource,
    exposure: Resource,
    reactive: Resource,
    transparency: Resource,
    output: Resource,
    jitter: [f32; 2],
    motion_scale: [f32; 2],
    render_size: [u32; 2],
    output_size: [u32; 2],
    sharpen: bool,
    sharpness: f32,
    milliseconds: f32,
    pre_exposure: f32,
    reset: bool,
    near: f32,
    far: f32,
    vertical_fov: f32,
    meters: f32,
    flags: u32,
}

pub(crate) struct Fsr {
    create: Create,
    destroy: Destroy,
    query: Query,
    dispatch: Dispatch,
    context: Handled,
    output: [u32; 2],
    version: String,
    _library: libloading::Library,
}

fn header(kind: u64) -> Header {
    Header {
        kind,
        next: null_mut(),
    }
}

fn check(action: &str, code: Code) -> Result<()> {
    if code == 0 {
        return Ok(());
    }
    Err(Error::new("gpu.fsr", format!("{action}: code {code}")))
}

fn text(name: *const c_char) -> String {
    if name.is_null() {
        return "unknown".to_owned();
    }
    unsafe { CStr::from_ptr(name) }.to_string_lossy().into_owned()
}

fn device(context: &Context) -> DeviceContext {
    DeviceContext {
        device: context.device.handle(),
        physical: context.physical,
        loader: context.instance.fp_v1_0().get_device_proc_addr as *const c_void,
    }
}

fn format(format: vk::Format) -> u32 {
    match format {
        vk::Format::R16G16B16A16_SFLOAT => 4,
        vk::Format::R16G16_SFLOAT => 18,
        vk::Format::R32_SFLOAT => 28,
        _ => 0,
    }
}

const NOTHING: Resource = Resource {
    image: vk::Image::null(),
    kind: 0,
    format: 0,
    size: [0; 2],
    depth: 0,
    mips: 0,
    flags: 0,
    usage: 0,
    state: 0,
};

fn resource(gpu: &Gpu, id: ImageId, state: u32) -> Resource {
    let image = &gpu.images[id.0 as usize];
    Resource {
        image: image.raw,
        kind: TEXTURE_2D,
        format: format(image.desc.format.raw()),
        size: [image.desc.width, image.desc.height],
        depth: 1,
        mips: image.desc.mips,
        flags: 0,
        usage: WRITABLE,
        state,
    }
}

impl Fsr {
    pub fn new(context: &Context) -> Result<Self> {
        const CODE: &str = "gpu.fsr";
        let library = open(
            CODE,
            &vendor_folder("fsr", "fsr")?.join("amd_fidelityfx_loader_vk.dll"),
        )?;
        let find = |name| address(CODE, &library, name);
        let mut fsr = unsafe {
            Self {
                create: std::mem::transmute::<*const c_void, Create>(find(c"ffxCreateContext")?),
                destroy: std::mem::transmute::<*const c_void, Destroy>(find(c"ffxDestroyContext")?),
                query: std::mem::transmute::<*const c_void, Query>(find(c"ffxQuery")?),
                dispatch: std::mem::transmute::<*const c_void, Dispatch>(find(c"ffxDispatch")?),
                context: null_mut(),
                output: [0; 2],
                version: String::new(),
                _library: library,
            }
        };
        fsr.version = fsr.newest(context)?;
        Ok(fsr)
    }

    fn newest(&self, context: &Context) -> Result<String> {
        const MOST: usize = 16;
        let mut device = device(context);
        let mut count = MOST as u64;
        let (mut ids, mut names) = ([0; MOST], [null(); MOST]);
        let mut query = VersionsQuery {
            header: header(VERSIONS),
            effect: UPSCALE,
            device: from_mut(&mut device).cast(),
            count: &mut count,
            ids: ids.as_mut_ptr(),
            names: names.as_mut_ptr(),
        };
        check("list versions", unsafe {
            (self.query)(null_mut(), &mut query.header)
        })?;
        if count == 0 {
            return Err(Error::new("gpu.fsr", "no version runs on this device"));
        }
        Ok(text(names[0]))
    }

    fn render_size(&self, quality: UpscalerQuality, output: [u32; 2]) -> Result<[u32; 2]> {
        let mut size = [0; 2];
        let [width, height] = &mut size;
        let mut query = SizeQuery {
            header: header(RENDER_SIZE),
            output,
            quality: match quality {
                UpscalerQuality::Native => 0,
                UpscalerQuality::Quality => 1,
                UpscalerQuality::Balanced => 2,
                UpscalerQuality::Performance => 3,
            },
            width,
            height,
        };
        check("render size", unsafe {
            (self.query)(null_mut(), &mut query.header)
        })?;
        if size.contains(&0) {
            return Err(Error::new("gpu.fsr", "this mode is not available"));
        }
        Ok(size)
    }

    fn release(&mut self) {
        if !self.context.is_null() {
            unsafe { (self.destroy)(&mut self.context, null()) };
            self.context = null_mut();
        }
    }
}

impl Provider for Fsr {
    fn vendor(&self) -> UpscalerVendor {
        UpscalerVendor::Fsr
    }

    fn version(&self) -> &str {
        &self.version
    }

    fn configure(
        &mut self,
        context: &Context,
        quality: UpscalerQuality,
        output: [u32; 2],
    ) -> Result<[u32; 2]> {
        self.release();
        let render = self.render_size(quality, output)?;
        let mut version = VersionDesc {
            header: header(API_VERSION),
            version: BUILT_AGAINST,
        };
        let mut backend = BackendDesc {
            header: Header {
                kind: VULKAN,
                next: &mut version.header,
            },
            device: device(context),
        };
        let mut desc = CreateDesc {
            header: Header {
                kind: UPSCALE,
                next: &mut backend.header,
            },
            flags: FLAGS,
            render,
            output,
            message: null(),
        };
        check("create", unsafe {
            (self.create)(&mut self.context, &mut desc.header, null())
        })?;
        self.output = output;
        let mut provider = ProviderQuery {
            header: header(PROVIDER_VERSION),
            id: 0,
            name: null(),
        };
        if unsafe { (self.query)(&mut self.context, &mut provider.header) } == 0 {
            self.version = text(provider.name);
        }
        Ok(render)
    }

    fn record(&self, gpu: &Gpu, commands: vk::CommandBuffer, inputs: &UpscalerInputs) -> Result<()> {
        let read = |id| resource(gpu, id, STATE_READ);
        let desc = DispatchDesc {
            header: header(DISPATCH),
            commands,
            color: read(inputs.color),
            depth: read(inputs.depth),
            motion: read(inputs.motion),
            exposure: NOTHING,
            reactive: NOTHING,
            transparency: NOTHING,
            output: resource(gpu, inputs.output, STATE_WRITTEN),
            jitter: inputs.jitter,
            motion_scale: inputs.size.map(|side| side as f32),
            render_size: inputs.size,
            output_size: self.output,
            sharpen: false,
            sharpness: 0.0,
            milliseconds: inputs.milliseconds,
            pre_exposure: 1.0,
            reset: inputs.reset,
            near: inputs.near,
            far: f32::MAX,
            vertical_fov: inputs.vertical_fov,
            meters: 1.0,
            flags: 0,
        };
        let mut context = self.context;
        check("upscale", unsafe { (self.dispatch)(&mut context, &desc.header) })
    }
}

impl Drop for Fsr {
    fn drop(&mut self) {
        self.release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_match_the_header_of_the_sdk() {
        assert_eq!(size_of::<Resource>(), 48);
        assert_eq!(size_of::<CreateDesc>(), 48);
        assert_eq!(size_of::<DispatchDesc>(), 432);
    }
}
