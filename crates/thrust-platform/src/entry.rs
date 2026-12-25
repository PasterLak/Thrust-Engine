#[cfg(target_os = "android")]
pub(crate) use crate::android::{event_loop, safe_area};
#[cfg(all(target_os = "android", feature = "gl"))]
pub(crate) use crate::gl::{release_surfaces, restore_surfaces};
use thrust_core::Result;

#[doc(hidden)]
pub type Play = fn() -> Result<()>;

#[cfg(not(all(target_os = "android", feature = "gl")))]
pub(crate) fn restore_surfaces(_: &crate::Window) -> Result<()> {
    Ok(())
}

#[cfg(not(all(target_os = "android", feature = "gl")))]
pub(crate) fn release_surfaces() {}

#[cfg(not(target_os = "android"))]
pub(crate) fn event_loop()
-> std::result::Result<winit::event_loop::EventLoop<()>, winit::error::EventLoopError> {
    winit::event_loop::EventLoop::new()
}

#[cfg(not(target_os = "android"))]
pub(crate) fn safe_area(_: [u32; 2]) -> Option<[u32; 4]> {
    None
}

#[cfg(target_os = "android")]
#[macro_export]
macro_rules! android_entry {
    ($play:path) => {
        #[allow(unsafe_code)]
        #[unsafe(no_mangle)]
        fn android_main(app: $crate::android::AndroidApp) {
            $crate::android::enter(app, $play);
        }
    };
}

#[cfg(not(target_os = "android"))]
#[macro_export]
macro_rules! android_entry {
    ($play:path) => {
        const _: $crate::Play = $play;
    };
}
