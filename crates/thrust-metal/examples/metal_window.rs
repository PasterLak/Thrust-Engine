#[cfg(target_os = "macos")]
#[path = "../../thrust-gl/examples/support/mod.rs"]
mod support;

#[cfg(target_os = "macos")]
fn main() -> thrust_core::Result<()> {
    use thrust_metal::{Metal, MetalConfig, MetalContext};

    support::window::run::<Metal>("Thrust Metal", |window| {
        MetalContext::for_window(window, MetalConfig::default())
    })
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("Metal needs macOS");
}
