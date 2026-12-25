mod support;

use thrust_core::Result;
use thrust_gl::OpenGl;
use thrust_platform::{GlConfig, GlContext, GlFlavor};

fn main() -> Result<()> {
    support::window::run::<OpenGl>("Thrust OpenGL", |window| {
        let config = GlConfig {
            flavor: GlFlavor::Desktop,
            debug: std::env::args().len() > 1,
            vertical_sync: true,
        };
        GlContext::for_window(window, config)
    })
}
