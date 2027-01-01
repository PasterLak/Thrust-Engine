mod actions;
#[cfg(target_os = "android")]
#[doc(hidden)]
pub mod android;
mod clipboard;
mod clock;
mod combos;
mod composing;
mod console;
mod cores;
#[cfg(not(target_family = "wasm"))]
mod crash;
mod cursor;
mod download;
mod entry;
#[cfg(target_os = "linux")]
mod entry_name;
mod font;
mod gamepad;
mod gestures;
#[cfg(all(feature = "gl", not(target_family = "wasm")))]
mod gl;
#[cfg(all(feature = "gl", target_family = "wasm"))]
#[path = "gl_web.rs"]
mod gl;
#[cfg(all(feature = "webgpu", target_family = "wasm"))]
mod gpu_web;
mod handles;
mod headset;
#[cfg(windows)]
mod icons;
mod input;
mod keys;
mod languages;
mod layout;
mod memory;
mod message;
#[cfg(all(feature = "metal", any(target_os = "macos", target_os = "ios")))]
mod metal;
mod names;
mod orientation;
mod packaged;
mod picture;
#[cfg(target_os = "macos")]
mod quit;
mod saves;
mod touch;
mod typing;
#[cfg(target_family = "wasm")]
mod web;
mod window;

pub use actions::{Action, Actions, Answer, Slot};
#[cfg(target_os = "android")]
pub use android::{data_folder, packaged_file};
pub use clipboard::{clipboard, set_clipboard};
pub use clock::{Instant, uptime};
pub use combos::Combo;
pub use console::{arguments, log};
pub use cores::fast_cores;
#[cfg(not(target_family = "wasm"))]
pub use crash::{CrashDesc, CrashReport, Crashes, trail};
pub use cursor::{CursorId, CursorImage};
pub use download::Download;
#[doc(hidden)]
pub use entry::Play;
pub use font::system_font;
pub use gamepad::{Button, GAMEPADS, Gamepad, GamepadState, Rumble};
pub use gestures::{Drag, Gesture, Gestures, Pair, Side};
#[cfg(feature = "gl")]
pub use gl::{GlConfig, GlContext, GlFlavor, GlHelper};
#[cfg(all(feature = "webgpu", target_family = "wasm"))]
pub use gpu_web::WebGpuSurface;
pub use headset::headset_runtime;
pub use input::{Input, Key, Press};
pub use languages::languages;
pub use layout::{DEFAULT_BUTTONS, Layout, MENU_BUTTONS};
pub use memory::return_free_memory;
pub use message::show_error;
#[cfg(all(feature = "metal", any(target_os = "macos", target_os = "ios")))]
pub use metal::MetalSurface;
pub use orientation::{Orientation, set_orientation};
pub use packaged::PackagedFile;
#[cfg(not(target_os = "android"))]
pub use packaged::packaged_file;
pub use saves::{Entry, Loaded, Save, Saves, Upgrade};
pub use touch::Touch;
pub use typing::{Modifiers, Stroke, Typed};
pub use window::{Flow, Host, Window, WindowConfig, run};
