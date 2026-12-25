#[cfg(any(target_os = "macos", target_os = "ios"))]
#[path = "../../thrust-gl/examples/support/mod.rs"]
mod support;

#[cfg(any(target_os = "macos", target_os = "ios"))]
fn main() -> thrust_core::Result<()> {
    use support::{Stage, asked, cache, landing, planets, shifting};
    use thrust_metal::{Metal, MetalConfig, MetalContext, Quality};

    let stage = |name: &str, quality: Quality| {
        let context = MetalContext::offscreen(MetalConfig {
            low_power: asked("--low-power"),
            ..MetalConfig::default()
        })?;
        Stage::<Metal>::new(cache(name)?, context, quality)
    };
    let all = !["--planets", "--landing", "--shifting"].into_iter().any(asked);
    if all || asked("--planets") {
        let mut stage = stage("metal-planets", Quality::desktop())?;
        planets::run(&mut stage)?;
        stage.finish()?;
    }
    if all || asked("--landing") {
        let mut stage = stage("metal-landing", Quality::desktop())?;
        landing::run(&mut stage)?;
        stage.finish()?;
    }
    if all || asked("--shifting") {
        let mut stage = stage("metal-shifting", shifting::quality())?;
        shifting::run(&mut stage)?;
        stage.finish()?;
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
fn main() {
    println!("Metal needs macOS or iOS");
}
