#![allow(clippy::missing_const_for_thread_local)]

use super::{failed, hidden, sides};
use crate::Window;
use glutin::config::Config;
use glutin::context::{PossiblyCurrentContext, PossiblyCurrentGlContext};
use glutin::display::{Display, GlDisplay};
use glutin::surface::{GlSurface, Surface, SurfaceAttributesBuilder, SwapInterval, WindowSurface};
use raw_window_handle::HasWindowHandle;
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use thrust_core::{Error, Result};

pub type Shown = RefCell<Option<Surface<WindowSurface>>>;

pub struct Kept {
    pub display: Display,
    pub config: Config,
    pub interval: SwapInterval,
    pub context: Weak<PossiblyCurrentContext>,
    pub surface: Weak<Shown>,
}

thread_local! {
    static KEPT: RefCell<Vec<Kept>> = const { RefCell::new(Vec::new()) };
}

pub fn keep(entry: Kept) {
    KEPT.with_borrow_mut(|kept| {
        kept.retain(|entry| entry.surface.strong_count() > 0);
        kept.push(entry);
    });
}

fn living(entry: &Kept) -> Option<(Rc<PossiblyCurrentContext>, Rc<Shown>)> {
    Some((entry.context.upgrade()?, entry.surface.upgrade()?))
}

pub fn release() {
    KEPT.with_borrow(|kept| {
        for (context, surface) in kept.iter().filter_map(living) {
            if hidden::make_current(&context).is_err() {
                let _ = context.make_not_current_in_place();
            }
            surface.take();
        }
    });
}

pub fn restore(window: &Window) -> Result<()> {
    let lost = Error::wrap("gl.context", "window handle");
    let handle = window.window_handle().map_err(lost)?.as_raw();
    let [width, height] = sides(window.size());
    KEPT.with_borrow(|kept| {
        for entry in kept {
            let Some((context, shown)) = living(entry) else {
                continue;
            };
            let attributes = SurfaceAttributesBuilder::<WindowSurface>::new().build(handle, width, height);
            let surface = unsafe { entry.display.create_window_surface(&entry.config, &attributes) }
                .map_err(failed("surface"))?;
            context.make_current(&surface).map_err(failed("make current"))?;
            let _ = surface.set_swap_interval(&context, entry.interval);
            shown.replace(Some(surface));
        }
        Ok(())
    })
}
