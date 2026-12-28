#[cfg(any(target_os = "macos", target_os = "ios"))]
#[path = "../../thrust-gl/examples/support/mod.rs"]
mod support;

#[cfg(any(target_os = "macos", target_os = "ios"))]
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

#[cfg(any(target_os = "macos", target_os = "ios"))]
fn main() -> thrust_core::Result<()> {
    use counting::ALLOCATIONS;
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
        lighting::run(&mut stage("metal-lighting")?, &ALLOCATIONS)?;
    }
    if all || asked("--splats") {
        splats::run(&mut stage("metal-splats")?, &ALLOCATIONS)?;
    }
    if all || asked("--surfaces") {
        surfaces::run(&mut stage("metal-surfaces")?)?;
    }
    if all || asked("--screens") {
        screens::run(&mut stage("metal-screens")?, &ALLOCATIONS)?;
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
fn main() {
    println!("Metal needs macOS or iOS");
}
