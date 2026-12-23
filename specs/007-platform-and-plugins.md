# 007 Platform and plugins

## Goal
Contain operating system differences in one crate and make development reloads fast.

## Platform
`thrust-platform` covers windows, input, clocks, files, dynamic libraries and thread placement. Windows is implemented and tested. Linux must keep compiling once CI exists, and is supported in M10. Headless crates are tested on Linux from M2, because servers usually run there. Paths, line endings and case sensitivity are handled as if Linux were already supported.

Input arrives as raw events with timestamps and becomes a snapshot per simulation step. Actions map to devices by code. Recorded input is stored at the snapshot level.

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
