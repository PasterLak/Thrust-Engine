#[cfg(any(target_os = "macos", target_os = "ios"))]
#[path = "../../thrust-gl/examples/support/mod.rs"]
mod support;

#[cfg(any(target_os = "macos", target_os = "ios"))]
fn main() -> thrust_core::Result<()> {
    use support::{Stage, asked, cache, show};
    use thrust_metal::{Metal, MetalConfig, MetalContext, Quality};

    let (quality, level) = if asked("--phone") {
        (Quality::phone(), "phone")
    } else {
        (Quality::desktop(), "desktop")
    };
    let context = MetalContext::offscreen(MetalConfig {
        low_power: asked("--low-power"),
        ..MetalConfig::default()
    })?;
    println!("{level} quality");
    let mut stage = Stage::<Metal>::new(cache("metal-village")?, context, quality)?;
    show(&mut stage, &format!("metal-{level}"))
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
fn main() {
    println!("Metal needs macOS or iOS");
}
