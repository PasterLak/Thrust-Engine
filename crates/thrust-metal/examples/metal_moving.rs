#[cfg(target_os = "macos")]
#[path = "../../thrust-gl/examples/support/mod.rs"]
mod support;

#[cfg(target_os = "macos")]
mod counting {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicUsize, Ordering};

    pub struct Counting;

    pub static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

    #[global_allocator]
    static ALLOCATOR: Counting = Counting;

    #[allow(unsafe_code)]
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
            unsafe { System.alloc(layout) }
        }

        unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
            unsafe { System.dealloc(pointer, layout) };
        }
    }
}

#[cfg(target_os = "macos")]
fn main() -> thrust_core::Result<()> {
    use support::{Stage, asked, cache, moving};
    use thrust_metal::{Metal, MetalConfig, MetalContext, Quality};

    let context = MetalContext::offscreen(MetalConfig {
        low_power: asked("--low-power"),
        ..MetalConfig::default()
    })?;
    let mut stage = Stage::<Metal>::new(cache("metal-moving")?, context, Quality::desktop())?;
    moving::run(&mut stage, &counting::ALLOCATIONS)
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("Metal needs macOS");
}
