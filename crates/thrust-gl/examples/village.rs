mod support;

use support::{Stage, asked, cache, show};
use thrust_core::Result;
use thrust_gl::{OpenGl, Quality};
use thrust_platform::{GlConfig, GlContext, GlFlavor};

fn main() -> Result<()> {
    let (quality, level) = if asked("--phone") {
        (Quality::phone(), "phone")
    } else {
        (Quality::desktop(), "desktop")
    };
    let (flavor, interface) = if asked("--es") {
        (GlFlavor::Embedded, "es")
    } else {
        (GlFlavor::Desktop, "gl")
    };
    let context = GlContext::offscreen(GlConfig {
        flavor,
        debug: !asked("--measure"),
        vertical_sync: false,
    })?;
    println!("{level} quality");
    let mut stage = Stage::<OpenGl>::new(cache("gl-village")?, context, quality)?;
    let coding = if asked("--etc2") { "-etc2" } else { "" };
    show(&mut stage, &format!("{interface}-{level}{coding}"))
}
