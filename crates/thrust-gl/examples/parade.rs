#[path = "support/planets.rs"]
#[allow(dead_code)]
mod planets;
#[path = "support/scene.rs"]
#[allow(dead_code)]
mod scene;
#[path = "support/showing.rs"]
mod showing;

use thrust_core::Result;
use thrust_gl::OpenGl;
use thrust_platform::{GlConfig, GlContext, GlFlavor, Window};
use thrust_raster::{Globe, Ring};

fn open(window: &Window) -> Result<GlContext> {
    GlContext::for_window(
        window,
        GlConfig {
            flavor: GlFlavor::Desktop,
            debug: false,
            vertical_sync: true,
        },
    )
}

fn main() -> Result<()> {
    showing::start::<OpenGl>(open)
}
