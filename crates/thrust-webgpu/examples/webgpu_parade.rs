#[cfg(target_family = "wasm")]
#[path = "../../thrust-gl/examples/support/planets.rs"]
#[allow(dead_code)]
mod planets;
#[cfg(target_family = "wasm")]
#[path = "../../thrust-gl/examples/support/scene.rs"]
#[allow(dead_code)]
mod scene;
#[cfg(target_family = "wasm")]
#[path = "../../thrust-gl/examples/support/showing.rs"]
mod showing;

#[cfg(target_family = "wasm")]
use thrust_raster::{Globe, Ring};

#[cfg(target_family = "wasm")]
fn main() -> thrust_core::Result<()> {
    showing::start::<thrust_webgpu::WebGpu>(thrust_webgpu::WebGpuContext::for_window)
}

#[cfg(not(target_family = "wasm"))]
fn main() {
    println!("WebGPU needs a browser");
}
