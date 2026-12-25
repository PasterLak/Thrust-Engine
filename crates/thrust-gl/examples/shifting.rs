mod support;

use support::{Stage, asked, cache, shifting};
use thrust_core::Result;
use thrust_gl::OpenGl;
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
    let mut stage = Stage::<OpenGl>::new(cache("gl-shifting")?, context, shifting::quality())?;
    shifting::run(&mut stage)?;
    stage.finish()
}
