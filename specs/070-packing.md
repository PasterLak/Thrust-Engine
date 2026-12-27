# 070 Packing

## Goal
One command turns a game into a package that a player unpacks and starts, on a computer without the repository, Rust or an SDK.

## Command
`bash tools/pack.sh <package> <program>` packs a binary or an example for the system it runs on. Packages land in `.cache/packages` of the project.

| Option | Meaning | Default |
|---|---|---|
| `--for linux,windows,android` | Systems, separated by commas | The current one |
| `--title TEXT` | Name that players see | Name of the program |
| `--version 1.2.3` | Version | That of the crate |
| `--icon FILE.png` | Square picture from 256 pixels, 8 bit RGB or RGBA | The icon of the engine |
| `--assets FOLDER` | Files for the game | None |
| `--library NAME` | The `cdylib` that Android loads (`040-android.md`) | Name of the program |
| `--project FOLDER` | A game outside this repository | This repository |

## Packages
| System | Built on | Contents |
|---|---|---|
| Linux | Linux | `.tar.gz` with program, `assets`, `icon.png` and `install.sh`, which adds the game to the menu of the desktop, `--remove` takes it out |
| Windows | Windows with MSVC, Linux with MinGW | `.zip` with program and `assets`. Icon and version are inside the program, no console opens |
| Android | Any with the SDK | `.apk` for both processors, `ANDROID_ABI=arm64` for one |

- Windows programs carry the C and C++ libraries within them. With MinGW the command fails if the program asks for one that Windows lacks.
- Every package has a `NOTICES.txt` with the licences of the engine and of all crates that the program is built from. Licences of your own assets and of vendor libraries are up to you.
- Icons are scaled and resources written by Python alone. No resource compiler is needed with MSVC.
- `ANDROID_KEY` names your key file and `ANDROID_KEY_PASSWORD` holds its password. The package is then signed with it and not debuggable. Without them the debug key is used.
- The version code of Android is `major * 1000000 + minor * 1000 + patch`.

## Assets
`packaged_file(name)` of `thrust-platform` finds a file on every system: in the package on Android, beside the program on iOS, in `assets` beside the program elsewhere. It does not use the working folder.
```rust
let file = thrust_platform::packaged_file("game.pack")?;
let store = AssetStore::pack_within(&file.path, file.part)?;
```
- Cook textures for the coding the game asks for. A pack made for phones (ETC2) lacks the textures of PCs (BC).
- Games on `thrust-render` need a pack from `AssetStore::export`: it holds the compiled shaders. Without one they look for the shader compiler in the repository.

## Limits
- A Linux program needs the glibc of the system that built it, or a newer one. The command prints the version. Build on the oldest system you support.
- Libraries of DLSS, FSR and XeSS are not packed.
- Windows packages are not signed, so Windows warns at the first start.

## Tested
- Linux: `stroll` started and drew its village in a sandbox that saw only `/usr`, `/etc` and the unpacked folder. A game outside the repository, in a folder with spaces, read its asset.
- Windows: built with MinGW. Icon, version and imports were read back from the program. It was not started on Windows, and the way with MSVC was not run.
- Android: the script ran with stand-ins for the SDK, which checked the manifest, icons and contents only. No real package was built.

## Acceptance
- A packed example starts from a clean folder on each system.
