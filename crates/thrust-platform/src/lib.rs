#[cfg(target_os = "android")]
#[doc(hidden)]
pub mod android;
mod cores;
mod cursor;
mod entry;
mod font;
mod gamepad;
#[cfg(feature = "gl")]
mod gl;
mod headset;
#[cfg(windows)]
mod icons;
mod input;
mod keys;
mod layout;
mod message;
#[cfg(all(feature = "metal", any(target_os = "macos", target_os = "ios")))]
mod metal;
mod packaged;
mod picture;
mod touch;
mod typing;
mod window;

#[cfg(target_os = "android")]
pub use android::{data_folder, packaged_file};
pub use cores::fast_cores;
pub use cursor::{CursorId, CursorImage};
#[doc(hidden)]
pub use entry::Play;
pub use font::system_font;
pub use gamepad::{Button, GAMEPADS, Gamepad, GamepadState, Rumble};
#[cfg(feature = "gl")]
pub use gl::{GlConfig, GlContext, GlFlavor};
pub use headset::headset_runtime;
pub use input::{Input, Key, Press};
pub use layout::{DEFAULT_BUTTONS, Layout, MENU_BUTTONS};
pub use message::show_error;
#[cfg(all(feature = "metal", any(target_os = "macos", target_os = "ios")))]
pub use metal::MetalSurface;
pub use packaged::PackagedFile;
pub use touch::Touch;
pub use typing::{Modifiers, Stroke, Typed};
pub use window::{Flow, Host, Window, WindowConfig, run};
