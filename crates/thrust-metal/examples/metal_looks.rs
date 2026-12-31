#[cfg(any(target_os = "macos", target_os = "ios"))]
#[path = "../../thrust-gl/examples/support/mod.rs"]
mod support;

#[cfg(any(target_os = "macos", target_os = "ios"))]
fn main() -> thrust_core::Result<()> {
    use support::{Stage, asked, cache, lighting, screens, splats, surfaces};
    use thrust_metal::{Metal, MetalConfig, MetalContext, Quality};

    let stage = |name: &str| {
        let context = MetalContext::offscreen(MetalConfig {
            low_power: asked("--low-power"),
            ..MetalConfig::default()
        })?;
        Stage::<Metal>::new(cache(name)?, context, Quality::desktop())
    };
    let all = !["--lighting", "--splats", "--surfaces", "--screens"]
        .into_iter()
        .any(asked);
    if all || asked("--lighting") {
        lighting::run(&mut stage("metal-lighting")?)?;
    }
    if all || asked("--splats") {
        splats::run(&mut stage("metal-splats")?)?;
    }
    if all || asked("--surfaces") {
        surfaces::run(&mut stage("metal-surfaces")?)?;
    }
    if all || asked("--screens") {
        screens::run(&mut stage("metal-screens")?)?;
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
fn main() {
    println!("Metal needs macOS or iOS");
}
