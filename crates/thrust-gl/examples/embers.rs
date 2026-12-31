mod support;

use support::{Stage, asked, cache, embers};
use thrust_core::Result;
use thrust_gl::{OpenGl, Quality};
use thrust_platform::{GlConfig, GlContext, GlFlavor};

fn main() -> Result<()> {
    let context = GlContext::offscreen(GlConfig {
        flavor: if asked("--es") {
            GlFlavor::Embedded
        } else {
            GlFlavor::Desktop
        },
        debug: !asked("--measure"),
        vertical_sync: false,
    })?;
    let quality = Quality {
        reflections: 128,
        mirror_scale: 0.7,
        ..Quality::desktop()
    };
    let mut stage = Stage::<OpenGl>::new(cache("gl-embers")?, context, quality)?;
    embers::run(&mut stage)
}
