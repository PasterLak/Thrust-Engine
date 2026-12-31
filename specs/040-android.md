# 040 Android

## Goal
Programs of the OpenGL renderer (`022-opengl.md`) run on phones and tablets with Android 8 and later from the same source, in one small package made by one script, without Gradle, Java or an IDE.

## Program
Android loads a library and calls it, so a program for it is a `cdylib`, an example or the library of a crate, with one line in place of `main`:
```rust
thrust_platform::android_entry!(play);
fn play() -> Result<()> { thrust_platform::run(config, &mut game) }
```
On other systems the line only checks the type of `play`. A game keeps its code in a library with `crate-type = ["cdylib", "rlib"]`, and a small `main` for the desktop calls the same function.

- The activity is Android's own `NativeActivity`. `winit` with `android-native-activity` gives window and input.
- Output of `println!` and `eprintln!` and panics go to the system log under the tag `RustStdoutStderr`.
- The process ends with its activity. `winit` allows one event loop per process and does not report the end of the activity, so a second start in an old process would hang. `thrust_activity`, named in the manifest, hooks the end.
- The manifest declares every kind of configuration change, new wallpaper colours too, so Android never starts the activity anew inside a living process.
- The back button and gesture are `Key::Escape`.
- `Window::safe_area` is the part that no bar of the system covers. The picture also fills the cutout of the camera.
- `set_orientation(Orientation::Landscape)` keeps the screen wide, both ways round, `Portrait` tall and `Free` leaves it to the system. It may be called at any time and does nothing on other systems.
- `data_folder` is the private folder for saved games and caches. `packaged_file` tells where a file of the package lies: path, start and length inside the package. `AssetStore::pack_within` reads a pack from there, nothing is unpacked or copied.

## Life cycle
| Event | What the engine does | What the program does |
|---|---|---|
| Home, other program, screen off | Fingers and keys are released, `Host::pause(true)`, the window surface is destroyed before Android takes the window | Save, pause the sound |
| Return | A new surface for the same context, then `Host::pause(false)`. Scenes and textures are still loaded | Go on with the sound |
| Rotation, folding, split screen | The activity stays, the surface follows | `Renderer::resize(window.size())` each frame, as on the desktop |
| The system ends the process | Nothing more is called | It was saved at the last pause |

`GlContext` registers its surface with the thread that made it, so programs need no code for this. A context that the driver lost is an error of `present`.

## For small GPUs
- Textures are ETC2 and EAC, which every ES 3.0 device reads, and are cooked on the PC. ASTC would need a second set, because old phones lack it.
- With `GL_EXT_multisampled_render_to_texture` samples stay in tile memory: no multisampled colour or depth buffer in RAM and no copy to resolve it. The picture is the same to the bit on an RTX 3060 Ti, whose driver has the functions without listing them. No emulator offers the extension. Without it, or if the driver refuses, a renderbuffer is resolved as before.
- Every pass starts with a clear and drops its depth, so no tile is loaded from memory or written back without need.
- With `GL_EXT_disjoint_timer_query` the GPU time is measured, and `Quality::frame_budget` chooses the render scale.
- `fast_cores` counts the cores that are at least half as fast as the best one. Use it for `JobsConfig::workers`: work divided evenly would otherwise wait for the slow cores.

## Package
`bash tools/android.sh build|run <package> <example or library>` makes a signed debug package in `.cache/android/<name>.apk`. It needs an SDK with build tools, a platform and an NDK, and a JDK.

- Rust builds with the clang of the NDK, `aapt2` writes manifest and resources, `zipalign` and `apksigner` finish. No `classes.dex`.
- The C++ library is linked statically. A missing symbol stops the build instead of the program on the phone.
- `--abi arm64|x86|all` chooses the processors, `all` is the default. `--assets FOLDER` puts files into the package.
- Libraries and packs are stored uncompressed on 16 KB pages. Android maps them from the package and installs no second copy.
- `--screen landscape|portrait` holds the screen that way from the first picture on. `set_orientation` can still change it.
- The debug key is made once in `.cache/android`. `ANDROID_KEY` and `ANDROID_KEY_PASSWORD` sign with your own key instead and drop `debuggable`.
- `--title`, `--version`, `--icon` and `--identity`, the name of the package, describe the game, `--project` names a workspace outside this one. `tools/pack.sh` passes them on (`070-packing.md`).

## Testing
- `run` starts an own emulator with its own disk below `.cache/android`, installs the package, starts it, checks pause, screen off, rotation, back and a new start, takes pictures and searches the log for errors.
- If the program draws nothing, it stops at once and shows its errors from the log.
- It never speaks to a device that it did not start: every command names the serial number of the emulator. It never starts or stops the `adb` server. If the server speaks another protocol version than the client, which would make the client restart it, the script stops and asks for `ADB` to name a fitting client.
- `ANDROID_PLAY="tap 540 1500; sleep 2"` gives commands for `input` of Android at the end, to get past a menu, and takes the picture `played`.
- `ANDROID_ANGLE=1` runs the program on ANGLE inside the emulator. Unlike the usual driver there it has GPU timers, which `Quality::frame_budget` needs.
- Times in the emulator are those of the PC and say nothing about a phone.

## Measured
Emulator with Android 16 on an i7-12700K and RTX 3060 Ti, village street with 20 000 grass tufts at 1080x2400: this says nothing about a phone.

| | |
|---|---:|
| Package with both processors, one of them | 4.1 MB, 1.9 and 2.2 MB |
| Start until the first picture, most of it shaders | 2.0 s to 2.9 s |
| Processor time to draw a frame | 0.7 ms |
| Buffers, textures and targets | 32 MB |

Android keeps compiled shaders itself, so the second start is shorter.

## Limits
- No gamepads, no text input and no vibration yet.
- Real devices are not tested: frame times, heat, `Quality::phone`, drivers of Adreno, Mali and PowerVR, sound delay.
- An audio stream may end when headphones are plugged in, and is not started again.

## Acceptance
- The script builds the package from a clean checkout.
- `phone` runs in the emulator, survives everything in the table above without an error in the log, and reports 0 problems.
- `village --es --phone` and `village --phone` still have 0 debug messages.
