use crate::drawing::Drawing;
use crate::{Headset, Session, failed};
use openxr as xr;
use std::ffi::c_void;
use thrust_core::{Error, HostLayer, Result};
use thrust_platform::{GlConfig, GlContext, GlFlavor, GuestGl};

const LOWEST: [u32; 2] = [3, 3];

impl Drawing for GlContext {
    type Graphics = xr::OpenGL;
    type Target = HostLayer;
    const SRGB: u32 = 0x8C43;

    fn target(&image: &u32, layer: u32, size: [u32; 2]) -> HostLayer {
        HostLayer { image, layer, size }
    }

    fn claim(&self) -> Result<()> {
        self.make_current()
    }

    fn settle(&self) {
        let _ = self.make_current();
    }
}

impl Drawing for GuestGl {
    type Graphics = xr::OpenGL;
    type Target = HostLayer;
    const SRGB: u32 = GlContext::SRGB;

    fn target(image: &u32, layer: u32, size: [u32; 2]) -> HostLayer {
        GlContext::target(image, layer, size)
    }

    fn claim(&self) -> Result<()> {
        self.make_current()
    }

    fn settle(&self) {
        let _ = self.make_current();
    }
}

impl Headset {
    pub fn start_guest(self, version: [u32; 2]) -> Result<Session<GuestGl>> {
        let least = self.least_opengl()?;
        if version < least {
            return Err(Error::new(
                "xr.opengl",
                format!("the headset needs OpenGL {}.{}", least[0], least[1]),
            ));
        }
        let context = GuestGl::current()?;
        let binding = binding(context.native())?;
        Session::open(self, context, &binding)
    }

    fn least_opengl(&self) -> Result<[u32; 2]> {
        if self.instance.exts().khr_opengl_enable.is_none() {
            return Err(Error::new("xr.opengl", "the OpenXR runtime does not take OpenGL"));
        }
        let needs = self
            .instance
            .graphics_requirements::<xr::OpenGL>(self.system)
            .map_err(failed("OpenGL version"))?;
        let least = needs.min_api_version_supported;
        Ok([u32::from(least.major()), u32::from(least.minor())])
    }

    pub fn start_classic(self, debug: bool) -> Result<(Session<GlContext>, GlContext)> {
        let least = self.least_opengl()?;
        let config = GlConfig {
            flavor: GlFlavor::Desktop,
            debug,
            vertical_sync: false,
        };
        let context = GlContext::offscreen_with(config, least.max(LOWEST))?;
        #[cfg(windows)]
        let binding = binding(context.native()?)?;
        #[cfg(not(windows))]
        let binding = binding([std::ptr::null(); 2])?;
        let session = Session::open(self, context.clone(), &binding)?;
        Ok((session, context))
    }
}

#[cfg(windows)]
fn binding([device, context]: [*const c_void; 2]) -> Result<xr::opengl::SessionCreateInfo> {
    Ok(xr::opengl::SessionCreateInfo::Windows {
        h_dc: device as isize,
        h_glrc: context as isize,
    })
}

#[cfg(not(windows))]
fn binding(_: [*const c_void; 2]) -> Result<xr::opengl::SessionCreateInfo> {
    Err(Error::new("xr.opengl", "headsets take OpenGL only on Windows"))
}
