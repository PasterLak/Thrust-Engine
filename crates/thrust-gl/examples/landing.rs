mod support;

use support::{Stage, asked, cache, landing};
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
    let mut stage = Stage::<OpenGl>::new(cache("gl-landing")?, context, Quality::desktop())?;
    landing::run(&mut stage)?;
    stage.finish()
}
