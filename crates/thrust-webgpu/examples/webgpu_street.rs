#[cfg(target_family = "wasm")]
#[path = "../../thrust-gl/examples/support/keeping.rs"]
mod keeping;
#[cfg(target_family = "wasm")]
#[path = "../../thrust-gl/examples/support/scene.rs"]
#[allow(dead_code)]
mod scene;
#[cfg(target_family = "wasm")]
#[path = "../../thrust-gl/examples/support/street_sound.rs"]
mod street_sound;
#[cfg(target_family = "wasm")]
#[path = "../../thrust-gl/examples/support/strolling.rs"]
mod strolling;

#[cfg(target_family = "wasm")]
fn main() -> thrust_core::Result<()> {
    use thrust_platform::{GlConfig, GlContext, GlFlavor};
    use thrust_webgpu::{WebGpu, WebGpuContext};

    if WebGpuContext::is_there() && !strolling::asked("webgl") {
        return strolling::start::<WebGpu>(WebGpuContext::for_window);
    }
    strolling::start::<thrust_gl::OpenGl>(|window| {
        let wishes = GlConfig {
            flavor: GlFlavor::Desktop,
            debug: false,
            vertical_sync: true,
        };
        GlContext::for_window(window, wishes)
    })
}

#[cfg(not(target_family = "wasm"))]
fn main() {
    println!("WebGPU needs a browser");
}
