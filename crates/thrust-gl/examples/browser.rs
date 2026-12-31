#[path = "support/keeping.rs"]
mod keeping;
#[path = "support/scene.rs"]
#[allow(dead_code)]
mod scene;
#[path = "support/street_sound.rs"]
mod street_sound;
#[path = "support/strolling.rs"]
mod strolling;

use strolling::asked;
use thrust_core::Result;
use thrust_gl::OpenGl;
use thrust_platform::{GlConfig, GlContext, GlFlavor, Window};

fn open(window: &Window) -> Result<GlContext> {
    let flavor = if asked("es") {
        GlFlavor::Embedded
    } else {
        GlFlavor::Desktop
    };
    let wishes = GlConfig {
        flavor,
        debug: asked("debug"),
        vertical_sync: !asked("free"),
    };
    GlContext::for_window(window, wishes)
}

fn main() -> Result<()> {
    strolling::start::<OpenGl>(open)
}
