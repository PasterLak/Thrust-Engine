# 008 Assets

## Goal
All expensive work happens before the program runs. Loading is a copy.

## Pipeline
`thrust-cook` converts sources to GPU-ready data. The cache key is a hash of the source, the settings and the cooker version. Unchanged assets are never cooked again. Cooking is parallel and gives identical output for identical input.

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
- Development builds watch sources and reload in place.

Assets can also be created from code, with no files. Procedural content is a first-class case, because agents produce it easily.

## Untrusted data
Package headers and offsets are validated on load. Parsers are fuzzed.

## Acceptance
- Cooking an unchanged project does no conversion work.
- Loading does not cause a frame over budget.
