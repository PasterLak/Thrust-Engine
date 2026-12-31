#[cfg(any(target_os = "macos", target_os = "ios"))]
#[path = "../../thrust-gl/examples/support/mod.rs"]
mod support;

#[cfg(any(target_os = "macos", target_os = "ios"))]
fn main() -> thrust_core::Result<()> {
    use support::{Stage, asked, cache, moving};
    use thrust_metal::{Metal, MetalConfig, MetalContext, Quality};

    let context = MetalContext::offscreen(MetalConfig {
        low_power: asked("--low-power"),
        ..MetalConfig::default()
    })?;
    let mut stage = Stage::<Metal>::new(cache("metal-moving")?, context, Quality::desktop())?;
    moving::run(&mut stage)
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
fn main() {
    println!("Metal needs macOS or iOS");
}
