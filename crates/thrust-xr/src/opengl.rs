use crate::drawing::Drawing;
use crate::{Headset, Session, failed};
use openxr as xr;
use thrust_core::{Error, HostLayer, Result};
use thrust_platform::{GlConfig, GlContext, GlFlavor};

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

impl Headset {
    pub fn start_classic(self, debug: bool) -> Result<(Session<GlContext>, GlContext)> {
        if self.instance.exts().khr_opengl_enable.is_none() {
            return Err(Error::new("xr.opengl", "the OpenXR runtime does not take OpenGL"));
        }
        let needs = self
            .instance
            .graphics_requirements::<xr::OpenGL>(self.system)
            .map_err(failed("OpenGL version"))?;
        let least = needs.min_api_version_supported;
        let least = [u32::from(least.major()), u32::from(least.minor())];
        let config = GlConfig {
            flavor: GlFlavor::Desktop,
            debug,
            vertical_sync: false,
        };
        let context = GlContext::offscreen_with(config, least.max(LOWEST))?;
        let binding = binding(&context)?;
        let session = Session::open(self, context.clone(), &binding)?;
        Ok((session, context))
    }
}

#[cfg(windows)]
fn binding(context: &GlContext) -> Result<xr::opengl::SessionCreateInfo> {
    let [device, context] = context.native()?;
    Ok(xr::opengl::SessionCreateInfo::Windows {
        h_dc: device as isize,
        h_glrc: context as isize,
    })
}

#[cfg(not(windows))]
fn binding(_: &GlContext) -> Result<xr::opengl::SessionCreateInfo> {
    Err(Error::new("xr.opengl", "headsets take OpenGL only on Windows"))
}
