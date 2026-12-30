# 008 Assets

## Goal
All expensive work happens before the program runs. Loading is a copy.

## Pipeline
`thrust-cook` converts sources to GPU-ready data. The cache key is a hash of the source, the settings and the cooker version. Size and time of the files a source refers to count too: the buffers of a `.gltf` and the `*.alpha.png` beside a picture. Unchanged assets are never cooked again. Cooking is parallel and gives identical output for identical input.

| Source | Cooked form |
|---|---|
| glTF | Meshlets, levels of detail, quantized vertices, skeletons, animations |
| PNG, EXR | Block-compressed mip chains |
| Slang | SPIR-V and reflection |
| Audio | Streamable compressed blocks |

## Runtime
- Assets are typed handles, usable at once, with a placeholder until loaded.
- Packages are memory-mapped, with a flat table indexed by a 64-bit id.
- Names resolve to ids at build time. Unknown names fail the build.
- Streaming works from priorities under fixed memory budgets.
- Textures stream by default. Shaders record the mip each texture needs, `streaming.rs` reads it back a few frames later and loads mips on worker threads. `Settings::texture_budget` limits memory. When it is full, the least needed mips go first. A texture or page that cannot be read, or whose reading panics, is reported once on standard error and stays at its coarser mips.
- A small mip tail of every texture is always resident, so nothing is ever missing.
- Packs are read by offset and are not held in memory.
- Development builds watch sources and reload in place.

Assets can also be created from code, with no files. Procedural content is a first-class case, because agents produce it easily.

Saved pictures can hold named notes as PNG text (`save_png_with_notes`, `read_png_notes`), such as the camera and settings needed to take them again.

## Untrusted data
Package headers and offsets are validated on load. A primitive with indices beyond its vertices, a part of a triangle or arrays of different length is an error, and `Mesh::check` guards every call into meshoptimizer. Every entry carries a checksum, and a wrong size is an error instead of a huge allocation. Tests cut and alter files. Fuzz targets do not exist yet.

## Acceptance
- Cooking an unchanged project does no conversion work.
- Loading does not cause a frame over budget.
