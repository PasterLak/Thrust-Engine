#[cfg(any(target_os = "macos", target_os = "ios"))]
#[path = "../../thrust-gl/examples/support/mod.rs"]
mod support;

#[cfg(any(target_os = "macos", target_os = "ios"))]
fn main() -> thrust_core::Result<()> {
    use thrust_metal::{Metal, MetalConfig, MetalContext};

    support::window::run::<Metal>("Thrust Metal", |window| {
        MetalContext::for_window(window, MetalConfig::default())
    })
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
fn main() {
    println!("Metal needs macOS or iOS");
}
