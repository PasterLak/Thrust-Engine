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
- Mesa's software driver `lvp` runs the engine at a few frames per second, which is enough for checks without a GPU: `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json`. It needs a processor with F16C: on older ones, such as Sandy Bridge, Mesa 25.2.8 with LLVM 20 aborts while it compiles a compute shader (`Cannot select ... load (s16)`). No real GPU has run the ray-traced renderer on Linux yet. `thrust-gl` runs on an Intel HD Graphics 3000.

Input arrives as raw events with timestamps and becomes a snapshot per simulation step. Actions map to devices by code. Recorded input is stored at the snapshot level.

## Gamepads
`Input` holds up to four gamepads in fixed slots. `gamepad(slot)` is one of them, `any_gamepad()` joins all for games with one player, `uses_gamepad()` tells which device was used last, so that a game can show fitting hints. A gamepad that was just connected counts as used.

- Buttons are named by place (`South` is A on Xbox and the cross on PlayStation). Up is positive on sticks, triggers go from 0 to 1 and also count as buttons.
- Sticks have a round rest zone of 20 % and are rescaled behind it, so games need no filter of their own.
- State is read once per frame before `Host::frame`. A window without focus sees gamepads at rest, and a button held when the focus returns counts only after it was released.
- Linux reads `/dev/input/event*` without `libudev`. Only devices whose capabilities in `/sys/class/input` contain the gamepad button block are opened, because closing an input device is slow. The folder time is checked once a second for new devices, and a device that cannot be opened yet is tried ten times. Pads that report themselves as plain joysticks are not supported.
- Windows reads XInput. One empty slot is probed every 250 ms, because asking for missing gamepads is slow. Pads without XInput, such as PlayStation ones, need a translation layer such as Steam Input.
- Vibration, motion sensors and battery state are not covered.

## Application icon
Every Windows program that links `thrust-platform` gets the engine icon, for the file, the window and the taskbar. `build.rs` turns `icon.ico` into a resource with id 32000, without a resource compiler. A project replaces it by linking its own icon resource with id 1: Windows and the window code both prefer the lower id.

## Static plugins
The default. Plugins are crates linked into the binary, with full inlining and no stable ABI concerns.

## DLL hot reload
Development only, for project code:
- The host executable owns the world, the GPU and all memory. Project code is built as a dynamic library.
- The boundary is a small C entry point that registers systems. Host and library must come from the same toolchain and engine build. A build identifier is checked on load.
- On change: finish the frame, copy the new library, load it, compare type layouts, re-register systems, and drop the old one only when nothing refers to it.
- A changed component layout is migrated through reflection by field name, or the run restarts from the last snapshot.
- Shipping builds link everything statically.

Stable third-party binary plugins are not planned. They would freeze internal interfaces for little gain.

## Vendor DLLs
Optional libraries such as DLSS are loaded only from the application directory by full path. Absence is a normal state, not an error.

## Acceptance
- An edited system is live in under 2 seconds in a small project.
- 100 consecutive reloads without a crash or growth in memory beyond the retained libraries.
