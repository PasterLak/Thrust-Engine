#![allow(unsafe_code)]

mod guest;
mod helper;
#[cfg(target_os = "android")]
mod surfaces;

use crate::Window;
use glutin::config::{Config, ConfigTemplateBuilder};
use glutin::context::{
    ContextApi, ContextAttributesBuilder, GlProfile, NotCurrentContext, NotCurrentGlContext,
    PossiblyCurrentContext, PossiblyCurrentGlContext, Version,
};
use glutin::display::{Display, DisplayApiPreference, GlDisplay};
use glutin::surface::{GlSurface, Surface, SurfaceAttributesBuilder, SwapInterval, WindowSurface};
pub use guest::GuestGl;
pub use helper::GlHelper;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use std::cell::RefCell;
use std::ffi::{CStr, c_void};
use std::num::NonZeroU32;
use std::rc::Rc;
#[cfg(target_os = "android")]
pub(crate) use surfaces::{release as release_surfaces, restore as restore_surfaces};
use thrust_core::{Error, Result};

const OLDEST: [u32; 2] = [3, 3];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GlFlavor {
    Desktop,
    Embedded,
}

#[derive(Clone, Copy, Debug)]
pub struct GlConfig {
    pub flavor: GlFlavor,
    pub debug: bool,
    pub vertical_sync: bool,
}

#[derive(Clone)]
pub struct GlContext {
    surface: Option<Rc<RefCell<Option<Surface<WindowSurface>>>>>,
    context: Rc<PossiblyCurrentContext>,
    display: Display,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    chosen: Config,
    flavor: GlFlavor,
    size: [u32; 2],
    _owner: Rc<Owner>,
}

enum Owner {
    Shown { _window: Window },
    Hidden { _anchor: hidden::Anchor },
}

fn failed(what: &'static str) -> impl FnOnce(glutin::error::Error) -> Error {
    Error::wrap("gl.context", what)
}

fn sides(size: [u32; 2]) -> [NonZeroU32; 2] {
    size.map(|side| NonZeroU32::new(side).unwrap_or(NonZeroU32::MIN))
}

fn create(
    display: &Display,
    config: GlConfig,
    [major, minor]: [u32; 2],
    window: Option<RawWindowHandle>,
) -> Result<(Config, NotCurrentContext)> {
    let mut template = ConfigTemplateBuilder::new()
        .with_depth_size(0)
        .with_stencil_size(0);
    template = match window {
        Some(window) => template.compatible_with_native_window(window),
        None => template.with_surface_type(glutin::config::ConfigSurfaceTypes::empty()),
    };
    let api = match config.flavor {
        GlFlavor::Desktop => ContextApi::OpenGl(Some(Version::new(major as u8, minor as u8))),
        GlFlavor::Embedded => ContextApi::Gles(Some(Version::new(3, 0))),
    };
    let attributes = ContextAttributesBuilder::new()
        .with_debug(config.debug)
        .with_profile(GlProfile::Core)
        .with_context_api(api)
        .build(window);
    let chosen = unsafe { display.find_configs(template.build()) }
        .map_err(failed("pixel formats"))?
        .next()
        .ok_or_else(|| Error::new("gl.context", "no usable pixel format"))?;
    let context =
        unsafe { display.create_context(&chosen, &attributes) }.map_err(failed("create context"))?;
    Ok((chosen, context))
}

impl GlContext {
    pub fn for_window(window: &Window, config: GlConfig) -> Result<Self> {
        let lost = Error::wrap("gl.context", "window handle");
        let raw = window.window_handle().map_err(lost)?.as_raw();
        let lost = Error::wrap("gl.context", "display handle");
        let display = window.display_handle().map_err(lost)?.as_raw();
        let owner = Owner::Shown {
            _window: window.clone(),
        };
        Self::on_window(raw, display, window.size(), (config, OLDEST), owner)
    }

    pub fn offscreen(config: GlConfig) -> Result<Self> {
        hidden::context(config, OLDEST)
    }

    pub fn offscreen_with(config: GlConfig, version: [u32; 2]) -> Result<Self> {
        hidden::context(config, version)
    }

    #[cfg(windows)]
    pub fn native(&self) -> Result<[*const c_void; 2]> {
        self.make_current()?;
        Ok(hidden::current())
    }

    fn on_window(
        window: RawWindowHandle,
        display: RawDisplayHandle,
        size: [u32; 2],
        (config, version): (GlConfig, [u32; 2]),
        owner: Owner,
    ) -> Result<Self> {
        #[cfg(windows)]
        let preference = DisplayApiPreference::Wgl(Some(window));
        #[cfg(target_os = "macos")]
        let preference = DisplayApiPreference::Cgl;
        #[cfg(not(any(windows, target_os = "macos")))]
        let preference = DisplayApiPreference::Egl;
        let display = unsafe { Display::new(display, preference) }.map_err(failed("display"))?;
        let (chosen, context) = create(&display, config, version, Some(window))?;
        let [width, height] = sides(size);
        let attributes = SurfaceAttributesBuilder::<WindowSurface>::new().build(window, width, height);
        let surface =
            unsafe { display.create_window_surface(&chosen, &attributes) }.map_err(failed("surface"))?;
        let context = context.make_current(&surface).map_err(failed("make current"))?;
        let interval = if config.vertical_sync {
            SwapInterval::Wait(NonZeroU32::MIN)
        } else {
            SwapInterval::DontWait
        };
        let _ = surface.set_swap_interval(&context, interval);
        let surface = Rc::new(RefCell::new(Some(surface)));
        let context = Rc::new(context);
        #[cfg(target_os = "android")]
        surfaces::keep(surfaces::Kept {
            display: display.clone(),
            config: chosen.clone(),
            interval,
            context: Rc::downgrade(&context),
            surface: Rc::downgrade(&surface),
        });
        Ok(Self {
            surface: Some(surface),
            context,
            display,
            chosen,
            flavor: config.flavor,
            size,
            _owner: Rc::new(owner),
        })
    }

    pub fn flavor(&self) -> GlFlavor {
        self.flavor
    }

    pub fn has_window(&self) -> bool {
        matches!(*self._owner, Owner::Shown { .. })
    }

    pub fn function(&self, name: &CStr) -> *const c_void {
        self.display.get_proc_address(name)
    }

    pub fn make_current(&self) -> Result<()> {
        if self.context.is_current() {
            return Ok(());
        }
        let surface = self.surface.as_ref().map(|surface| surface.borrow());
        match surface.as_ref().and_then(|surface| surface.as_ref()) {
            Some(surface) => self.context.make_current(surface).map_err(failed("make current")),
            None => hidden::make_current(&self.context),
        }
    }

    pub fn present(&mut self, size: [u32; 2]) -> Result<()> {
        let surface = self.surface.as_ref().map(|surface| surface.borrow());
        let Some(surface) = surface.as_ref().and_then(|surface| surface.as_ref()) else {
            return Ok(());
        };
        surface.swap_buffers(&self.context).map_err(failed("present"))?;
        if size != self.size {
            let [width, height] = sides(size);
            surface.resize(&self.context, width, height);
            self.size = size;
        }
        Ok(())
    }
}

#[cfg(windows)]
mod hidden {
    use super::{GlConfig, GlContext, Owner};
    use glutin::context::PossiblyCurrentContext;
    use raw_window_handle::{RawDisplayHandle, RawWindowHandle, Win32WindowHandle, WindowsDisplayHandle};
    use std::ffi::c_void;
    use std::num::NonZeroIsize;
    use std::ptr;
    use thrust_core::{Error, Result};

    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreateWindowExW(
            extended: u32,
            class: *const u16,
            title: *const u16,
            style: u32,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            parent: *mut c_void,
            menu: *mut c_void,
            instance: *mut c_void,
            parameter: *mut c_void,
        ) -> *mut c_void;
        fn DestroyWindow(window: *mut c_void) -> i32;
    }

    #[link(name = "opengl32")]
    unsafe extern "system" {
        fn wglGetCurrentDC() -> *const c_void;
        fn wglGetCurrentContext() -> *const c_void;
        fn wglMakeCurrent(device: *const c_void, context: *const c_void) -> i32;
    }

    pub fn current() -> [*const c_void; 2] {
        unsafe { [wglGetCurrentDC(), wglGetCurrentContext()] }
    }

    pub fn choose([device, context]: [*const c_void; 2]) -> bool {
        unsafe { wglMakeCurrent(device, context) != 0 }
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    }

    pub struct Anchor(*mut c_void);

    impl Drop for Anchor {
        fn drop(&mut self) {
            unsafe { DestroyWindow(self.0) };
        }
    }

    pub fn context(config: GlConfig, version: [u32; 2]) -> Result<GlContext> {
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let none = ptr::null_mut();
        let instance = unsafe { GetModuleHandleW(ptr::null()) };
        let window = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                0,
                0,
                0,
                16,
                16,
                none,
                none,
                instance,
                none,
            )
        };
        let handle =
            NonZeroIsize::new(window as isize).ok_or_else(|| Error::new("gl.context", "hidden window"))?;
        let owner = Owner::Hidden {
            _anchor: Anchor(window),
        };
        let mut window = Win32WindowHandle::new(handle);
        window.hinstance = NonZeroIsize::new(instance as isize);
        let window = RawWindowHandle::Win32(window);
        let display = RawDisplayHandle::Windows(WindowsDisplayHandle::new());
        GlContext::on_window(window, display, [16, 16], (config, version), owner)
    }

    pub fn make_current(_: &PossiblyCurrentContext) -> Result<()> {
        Err(Error::new("gl.context", "the surface is missing"))
    }
}

#[cfg(target_os = "macos")]
mod hidden {
    use super::{GlConfig, GlContext, Owner, create, failed};
    use glutin::context::{NotCurrentContext, PossiblyCurrentContext};
    use glutin::display::{Display, DisplayApiPreference};
    use objc2::MainThreadMarker;
    use raw_window_handle::{AppKitDisplayHandle, RawDisplayHandle};
    use std::rc::Rc;
    use thrust_core::{Error, Result};

    pub struct Anchor;

    pub fn context(config: GlConfig, version: [u32; 2]) -> Result<GlContext> {
        if MainThreadMarker::new().is_none() {
            return Err(Error::new(
                "gl.context",
                "macOS needs the main thread for a context",
            ));
        }
        let system = RawDisplayHandle::AppKit(AppKitDisplayHandle::new());
        let display =
            unsafe { Display::new(system, DisplayApiPreference::Cgl) }.map_err(failed("display"))?;
        let (chosen, context) = create(&display, config, version, None)?;
        let context = match context {
            NotCurrentContext::Cgl(context) => context.make_current_surfaceless(),
        }
        .map_err(failed("make current"))?;
        Ok(GlContext {
            surface: None,
            context: Rc::new(PossiblyCurrentContext::Cgl(context)),
            display,
            chosen,
            flavor: config.flavor,
            size: [0; 2],
            _owner: Rc::new(Owner::Hidden { _anchor: Anchor }),
        })
    }

    pub fn make_current(context: &PossiblyCurrentContext) -> Result<()> {
        match context {
            PossiblyCurrentContext::Cgl(context) => {
                context.make_current_surfaceless().map_err(failed("make current"))
            }
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod hidden {
    use super::{GlConfig, GlContext, Owner, create, failed};
    use glutin::api::egl::{device::Device, display::Display as EglDisplay};
    use glutin::context::{NotCurrentContext, PossiblyCurrentContext};
    use glutin::display::Display;
    use std::rc::Rc;
    use thrust_core::{Error, Result};

    pub struct Anchor;

    pub fn context(config: GlConfig, version: [u32; 2]) -> Result<GlContext> {
        let device = Device::query_devices()
            .map_err(failed("devices"))?
            .next()
            .ok_or_else(|| Error::new("gl.context", "no device"))?;
        let display = unsafe { EglDisplay::with_device(&device, None) }.map_err(failed("display"))?;
        let display = Display::Egl(display);
        let (chosen, context) = create(&display, config, version, None)?;
        let context = match context {
            NotCurrentContext::Egl(context) => context.make_current_surfaceless(),
        }
        .map_err(failed("make current"))?;
        Ok(GlContext {
            surface: None,
            context: Rc::new(PossiblyCurrentContext::Egl(context)),
            display,
            chosen,
            flavor: config.flavor,
            size: [0; 2],
            _owner: Rc::new(Owner::Hidden { _anchor: Anchor }),
        })
    }

    pub fn make_current(context: &PossiblyCurrentContext) -> Result<()> {
        match context {
            PossiblyCurrentContext::Egl(context) => {
                context.make_current_surfaceless().map_err(failed("make current"))
            }
        }
    }
}
