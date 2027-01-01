# 008 Assets

## Goal
All expensive work happens before the program runs. Loading is a copy.

## Pipeline
`AssetStore::folder` converts sources to GPU-ready data when they are first asked for, and keeps the result in a cache folder. The cache key is a hash of the source, the settings and the cooker version. Size and time of the files a source refers to count too: the buffers of a `.gltf` and the `*.alpha.png` beside a picture. Unchanged assets are never cooked again. Cooking is parallel and gives identical output for identical input.

| Source | Cooked form |
|---|---|
| glTF | Meshlets, levels of detail, quantized vertices, skeletons, animations |
| PNG, JPEG | Block-compressed mip chains |
| Slang | SPIR-V and reflection |
| Audio | Streamable compressed blocks |

## Runtime
- A pack is made with `AssetStore::export` from everything the program loaded. It has a flat table indexed by a 64-bit hash of name and settings. A name that is not in it is the error `asset.missing`.
- Streaming works from priorities under fixed memory budgets.
- Textures stream by default. Shaders record the mip each texture needs, `streaming.rs` reads it back a few frames later and loads mips on worker threads. `Settings::texture_budget` limits memory. When it is full, the least needed mips go first. A texture or page that cannot be read, or whose reading panics, is reported once on standard error and stays at its coarser mips.
- A small mip tail of every texture is always resident, so nothing is ever missing.
- Packs are read by offset and are not held in memory.
- Development builds watch sources and reload in place.

Assets can also be created from code, with no files. Procedural content is a first-class case, because agents produce it easily.

Saved pictures can hold named notes as PNG text (`save_png_with_notes`, `read_png_notes`), such as the camera and settings needed to take them again.

## Models
`load_model` and `load_rig` read `.gltf` and `.glb`, with buffers and pictures beside them, in the binary chunk or as base64 in the text.
- A picture within a model is named `model.glb#0` after its place in the file, and is loaded, cached, packed and streamed like any other.
- `MaterialSource` holds the textures and the factors for colour, roughness, metal and light. `emissive` includes `KHR_materials_emissive_strength`. It is zero when the model has a texture for it, because the renderers have none and the whole surface would shine.
- `cutout` needs `*.alpha.png` beside the picture, or the mode `MASK` and a picture with alpha of its own.
- Without indices the vertices are taken in order, without normals smooth ones are made. Lines, points and strips are refused.
- The renderers read occlusion, roughness and metal from one map, `arm`. A model with a separate picture for occlusion, a strength below 1, or no occlusion gets a map named `model.glb#arm<surface>-<occlusion>-<percent>`, mixed when it is cooked. Without this the unused red channel would darken the model. A picture whose name holds `arm`, `orm` or `occlusion` is taken as it is, since many libraries do not name its occlusion in the file.
- Occlusion on a second set of coordinates is left out.
- Not read: textures for light, other extensions than `KHR_texture_transform`, pictures in KTX2 and WebP, compressed meshes.

## Untrusted data
Package headers and offsets are validated on load. A primitive with indices beyond its vertices, a part of a triangle or arrays of different length is an error, and `Mesh::check` guards every call into meshoptimizer. Every entry carries a checksum, and a wrong size is an error instead of a huge allocation. Tests cut and alter files with `thrust_counting::harm` (`009-quality.md`).

## Acceptance
- Cooking an unchanged project does no conversion work.
- Loading does not cause a frame over budget.
