mod clock;
mod console;
mod cursor;
mod download;
mod font;
mod gamepad;
#[cfg(all(feature = "gl", not(target_family = "wasm")))]
mod gl;
#[cfg(all(feature = "gl", target_family = "wasm"))]
#[path = "gl_web.rs"]
mod gl;
mod handles;
mod headset;
#[cfg(windows)]
mod icons;
mod input;
mod keys;
mod layout;
mod message;
#[cfg(all(feature = "metal", any(target_os = "macos", target_os = "ios")))]
mod metal;
mod picture;
mod touch;
mod typing;
#[cfg(target_family = "wasm")]
mod web;
mod window;

pub use clock::{Instant, uptime};
pub use console::{arguments, log};
pub use cursor::{CursorId, CursorImage};
pub use download::Download;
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
pub use touch::Touch;
pub use typing::{Modifiers, Stroke, Typed};
pub use window::{Flow, Host, Window, WindowConfig, run};
