# 007 Platform and plugins

## Goal
Contain operating system differences in one crate and make development reloads fast.

## Platform
`thrust-platform` covers windows, input, clocks, files, dynamic libraries and thread placement. Windows is the main system. Linux builds, passes all tests and opens windows on X11 and Wayland. Headless crates are tested on Linux from M2, because servers usually run there. Paths, line endings and case sensitivity are handled as if Linux were already supported.

### Linux
- Packages on Ubuntu: `build-essential pkg-config libasound2-dev libxkbcommon-x11-0 curl xz-utils git python3`, a Vulkan 1.3 driver with ray query, and Rust from rustup. Other distributions have the same parts under other names.
- `tools/setup-sdk.sh` installs the pinned Vulkan SDK with `slangc` into `third_party/sdk/vulkan/x86_64`. `VULKAN_SDK` may point to another one.
- `dlss` compiles to nothing outside Windows. The built-in upscaler is used and a request for DLSS returns `render.dlss`.
- The GPU keeps the window and the display connection alive until it is destroyed, because closing a surface after the connection crashes Wayland drivers.
- X11 cannot lock the pointer, so it is confined to the window there.
- Mesa 25.2.8 loses instances or crashes when their mask changes between zero and another value from one frame to the next. Outside Windows `PARK_HIDDEN` keeps hidden instances in the tree, tiny and far below the scene, with a mask bit no ray uses.
- The feature `gl` adds `GlContext` on `glutin`: WGL on Windows, CGL on macOS, EGL elsewhere. Without a window, Windows uses a hidden one, CGL and EGL need none.
- Mesa's software driver `lvp` runs the engine at a few frames per second, which is enough for checks without a GPU: `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json`. No real GPU has been tested on Linux yet.

### macOS
- `thrust-gl` and `thrust-metal` run, `thrust-render` compiles but needs a Vulkan driver with ray query, which macOS does not have. Tested on an Intel Mac with macOS 26.
- The feature `metal` adds `MetalSurface`, a `CAMetalLayer` in the view of a window. Sizes are in pixels, not points.
- An OpenGL context needs the main thread. Elsewhere `GlContext` returns an error instead of waiting for ever, so tests that need one are skipped on macOS.

### iOS
- `thrust-metal` runs on iOS 16 and later. `thrust-gl` does not, and `thrust-render` neither: MoltenVK has no ray queries. Tested in the simulator with iOS 17.5, 18.0 and 26.5 on iPhone and iPad, never on a device, which is only built.
- `bash tools/ios.sh run thrust-metal metal_window -- 600` makes an app of an example or program and starts it in the simulator. `--shot FILE` takes a picture, `--files FOLDER` puts files beside the program, `device` builds for a real one and leaves signing to you, unless `IOS_PROFILE` names a development profile and `IOS_DEVICE` a phone: then it signs, installs and starts the app.
- The system chooses the size of the window. `Window::size` is the whole screen, `Window::safe_area` the part without notch and home bar as left, top, width and height.
- `Host::pause` tells that the program left the screen or came back: save there, iOS may end it without another word. No frame is asked for in between, drawing in the background is forbidden.
- `run` never returns. `Flow::Exit` and errors end the process, which Apple allows only for failures, so a game has no exit button.
- Files of the app lie beside the program (`std::env::current_exe`), the folder is read-only. Write to `Documents` or `Library/Caches` below `HOME`.
- UIKit forgets a frame that is asked for while drawing, and iOS 17 sleeps after one asked for later. So the next frame is asked for after drawing, and a timer wakes the loop once.
- The simulator has no ray tracing and shows the speed of the Mac, not of a phone.

### Android
See `040-android.md`.

Input arrives as raw events with timestamps and becomes a snapshot per simulation step. Actions map to devices by code. Recorded input is stored at the snapshot level.

## Sleeping programs
`Host::frame` returns when it wants the next frame. `Flow::Continue` asks for it at once, as games do. `Flow::Wait` sleeps until something happens to the window: input, size, focus or damage. `Flow::WaitAtMost` also wakes after the given time. A program that waits uses no processor time.

A window that is covered completely, minimized or not visible gets `Flow::Continue` frames about 30 times a second instead of as fast as possible: vertical sync does not hold it back, and macOS let it run at twice the rate of the screen. Covered windows are reported on macOS and X11, the rest is asked for on macOS only. Do not measure in a window while the screen is locked.

`fast_cores` counts the processors that are at least half as fast as the best one. On Windows, macOS and iOS it counts all.

`system_font` returns the bytes of a common sans-serif font of the system, or nothing.

## Loading
On Windows a window is black from the moment it appears until the first frame, also when its size changes. It is created hidden, gets a black background brush and is shown then.

`Window::show_picture` puts a small picture of RGBA pixels, top row first, in the middle of the window and paints the rest black. It needs no GPU, so a program can show progress while the device is still being made. Use it only before the first frame is presented. Outside Windows it does nothing.

`Host::start` blocks the window. A program that loads for longer shows its first picture there, makes the `Gpu`, because only the thread of the window may ask for its handle, and moves it to a thread that loads the rest. `Host::frame` shows the progress with `Flow::WaitAtMost` and takes the `Gpu` back.

## Touch
`Input::touches` lists up to ten fingers with place, start and movement since the last frame, as parts of the window like `Input::cursor`. A finger stays in the list for the frame in which it is lifted, so a short tap is never missed. The first finger also moves the cursor and holds `Key::Click`, so menus made for a mouse work. Nothing in it is special to iOS or Android.

`Gestures` reads the same fingers once a frame: `update(touches, size, delta)`, with the size of the window in points, so a gesture is as long on every screen. A game passes only the fingers that are not on its stick or buttons. `found` lists what happened in this frame, places are parts of the window:
- `Tap` with a `count`. The first of two taps is told at once, not after a wait, and the second has the count 2. It has to follow within 0.3 s and 40 points.
- `Hold` once after 0.45 s without a move, while the finger is still down.
- `Swipe` with a `Side` and a speed in points a second, when a finger leaves at 300 or faster. A held finger does not swipe.

`drag` is one finger that went more than 10 points. `pair` is two fingers: the middle, its move, `zoom` as a factor and `turn` in radians, clockwise on the screen, all since the last frame. When one of two fingers leaves, the other goes on as a drag that never swipes. A third finger is ignored. Nothing is allocated.

## Typing
`Input::typed` lists what was typed since the last frame, in order and with key repeat, at most 64 strokes. Text follows the keyboard layout. With Control or Alt a letter arrives as `Shortcut` and is named by its place on a US keyboard, so shortcuts work in every layout. Control and Alt together are AltGr and give text. On a Mac Command counts as Control, and Option gives text. There is no input method for scripts that need one. `Input::modifiers` holds the keys held now, for clicks. Programs that need the plain key use `presses`: every key press of the frame in order, with repeats and `held_modifiers`, at most 32. `text` joins what was typed, at most 256 bytes.

## Gamepads
`Input` holds up to four gamepads in fixed slots. `gamepad(slot)` is one of them, `any_gamepad()` joins all for games with one player, `uses_gamepad()` tells which device was used last, so that a game can show fitting hints. A gamepad that was just connected counts as used.

- Buttons are named by place (`South` is A on Xbox and the cross on PlayStation). Up is positive on sticks, triggers go from 0 to 1 and also count as buttons.
- Sticks have a round rest zone of 20 % and are rescaled behind it, so games need no filter of their own. Where a stick stands when its gamepad is first seen counts as rest too, 8 % around it, if that is less than half way out: a worn or stuck stick does not walk by itself.
- State is read once per frame before `Host::frame`. A window without focus sees gamepads at rest, and a button held when the focus returns counts only after it was released.
- Linux reads `/dev/input/event*` without `libudev`. Only devices whose capabilities in `/sys/class/input` contain the gamepad button block are opened, because closing an input device is slow. The folder time is checked once a second for new devices, and a device that cannot be opened yet is tried ten times. Pads that report themselves as plain joysticks are not supported.
- macOS reads the GameController framework: Xbox, PlayStation, Switch and MFi pads that the system supports. The list of pads is read every 250 ms. Vibration is missing there. Tested with a simulated controller, not with a real one.
- Windows reads XInput. One empty slot is probed every 250 ms, because asking for missing gamepads is slow. Pads without XInput, such as PlayStation and Switch ones, are read through `gilrs` and take the next free slot. They do not vibrate. While Steam Input translates such a pad it can fill two slots.
- `Host::rumble(slot)` is asked after every frame how strong the slow and the fast motor should run. Without an answer they stand still, as they do in a window without focus. Changes are sent in 16 steps, a running level is repeated every 500 ms. On Linux an effect ends by itself after a second, so a program that hangs does not leave a gamepad shaking.
- `Host::buttons` returns a `Layout`, pairs of `Button` and `Key` for the current situation, so that a game written for the keyboard also works with any gamepad. It may change from frame to frame: a button held meanwhile is not a new press. `DEFAULT_BUTTONS` and `MENU_BUTTONS` are ready lists. The default is empty, then the game reads the gamepads itself.
- With a layout the right stick also adds to `Input::look`, by time and with a curve for fine aim, and menu directions repeat while held. `Input::travel` joins the left stick with the movement keys, length at most 1.
- The left stick is also four `Tilt` buttons with hysteresis.
- Tests and replays feed `Input::set_gamepad` and `Input::play`.
- Motion sensors and battery state are not covered.

## Cursor
`Window::add_cursor` takes RGBA pixels and a hotspot once, `show_cursor` selects one of them or the arrow of the system. `shape_cursor` takes the CSS name of a shape the system has, such as `text` or `ew-resize`. `confine_cursor` keeps the cursor inside the window while it has the focus. The wish is renewed when the focus comes back.
## Application icon
Every Windows program that links `thrust-platform` gets the engine icon, for the file, the window and the taskbar. `build.rs` turns `icon.ico` into a resource with id 32000, without a resource compiler. A project replaces it by linking its own icon resource with id 1: Windows and the window code both prefer the lower id. `tools/pack.sh` does this (`070-packing.md`).

## Static plugins
The default. Plugins are crates linked into the binary, with full inlining and no stable ABI concerns.

## DLL hot reload
Development only, for project code, in `thrust-reload`. The engine has no reload code on its hot paths, and a shipped program links the project statically.

A project is a library with `crate-type = ["cdylib", "rlib"]`:
```rust
pub const PROJECT: Project = Project { types, systems, start };
thrust_reload::export!(PROJECT);
```
- `types` registers every component and resource of the project, `systems` adds systems to a schedule, `start` fills the world once.
- Shipping: `PROJECT.begin(&mut world)` returns the schedule. Nothing is loaded.
- Development: `Reloader::open(library, &mut world)`, then `run` for each step and `poll` between steps. `cargo build -p <project>` in another terminal makes the edit live. The host must not use project types, so it depends on the project only behind a shipping feature.
- The host owns the world and all memory. `crates/thrust-reload/tests/sample` is a complete host and project.

Rules of a reload:
- The library is copied, loaded and checked before the world is touched. If anything is refused, the old code keeps running and `poll` returns the error once.
- Host and library must come from the same engine sources, compiler, profile and features. A fingerprint is compared before any other call. Host and project share one Cargo workspace, because Cargo gives other workspaces other type ids. When features differ between two cargo commands, build both packages with one.
- `Reflect::shape` covers field names, order, offsets, types, size and storage. Types with an equal shape stay in place. Others are moved by field name with `Reflect::adapt`: new fields become zero, empty, `null` or the first choice. A new `Entity` field has no default and is refused, `Option<Entity>` works.
- A type that is no longer registered is removed from the world. A live type that was never registered is refused, because its layout cannot be compared.
- `Local` values and change ticks start again. Everything counts as changed once.
- A panic in a reloaded system becomes the error `reload.panic`, and the next edit can repair it.
- Old libraries stay loaded, because values and names in the world may point into them. Their copies are deleted by the next start.
- Host and project must not install a global allocator.
- Parallel loops inside the library enter the job system as guests. Set `JobsConfig::guests` to the number of workers plus one in the host, otherwise some loops run on one thread.
- After a reload, give `Agent::replace_registry` the value of `Reloader::registry`. Saved states are dropped only if a type changed.

Stable third-party binary plugins are not planned. They would freeze internal interfaces for little gain.

## Vendor DLLs
Optional libraries are loaded by full path from the folders `dlss`, `neural`, `fsr` and `xess` beside the program. Absence is a normal state, not an error. A program that was not built by `tools/pack.sh` also looks in `third_party/sdk` of the repository. `pack.sh` sets `THRUST_PACKED`, which leaves that path out.

## Acceptance
- An edited system is live in under 2 seconds in a small project.
- 100 consecutive reloads without a crash or growth in memory beyond the retained libraries, with the same state hash as a run without reloads.
