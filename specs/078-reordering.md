# 078 Reordering

## Goal
Paths of stills and of the photo mode (074) hit different materials next to each other, and a card that runs neighbours together then waits for the slowest. Cards that can sort such work are told how to.

## Design
- Rays stay inline queries. The path shader has a second entry for a ray generation stage, `path_launched`. `path_sorted` adds one line after the closest hit of each bounce: `ReorderThread` with the lowest 8 bits of the material, sky as a kind of its own.
- `thrust-gpu` makes the pipeline and its table with one record (`Gpu::create_launch_pipeline`), `Groups::Rays` starts it. No hit or miss shaders.
- It is used only where `VK_EXT_ray_tracing_invocation_reorder` is present and the driver says that it really sorts. `GpuCaps::launches` is then `Sorted`. On every other card nothing is switched on: no extension, no other stage in layouts and barriers, the compute path as before.
- `Gpu::with_launches` switches on the pipeline without sorting (`Plain`) where cards have ray tracing pipelines, to test it.
- The real-time picture keeps compute shaders. Its rays are short and nearly alike.

## Limits
- Cards that sort: GeForce RTX 40 and later, by their makers' word. RTX 20 and 30 accept the call and do nothing, so they keep the compute path.
- **Not measured.** No card that sorts was at hand. There is no claim about speed, and the hint may need other bits.
- A packed game takes the sorted shader only when it was packed on a computer that sorts, otherwise it uses the compute path.
- Shaders that are reloaded while the program runs do not change the launched path.

## Acceptance
- `cargo run --release -p thrust-render --example launch` starts a small ray generation shader with validation: every ray writes its place, no messages. Passed with the software driver of Mesa.
- `still --launch --validation` gives the picture of `still`. Open: the software driver of Mesa 26.2 crashes in the path shader, with and without `--launch`, so this waits for a card that traces rays.
- `spirv-val` accepts `path_sorted`.
- To do on a card that sorts: `still --samples 256` with and without the extension, both times in this table, and the feature leaves if it does not gain.
