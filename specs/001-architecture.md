# 001 Architecture

## Goal
Small crates, strict direction of dependencies, and extension without modification.

## Layers
A crate may use only crates from lower layers.

| Layer | Crates |
|---|---|
| L0 | `thrust-core` math, errors, slots with generations (`Slots`), free ranges (`Ranges`), worker threads with bounded queues (`Workers`), quick maps, easing. `thrust-jobs` scheduler. `thrust-counting` allocator that counts, for tests and examples alone |
| L1 | `thrust-platform` window, input, files, time. `thrust-text` order and shape of letters. `thrust-gpu` Vulkan. `thrust-ecs` world. `thrust-spatial` spatial queries. `thrust-rules` facts and rules. `thrust-minds` behaviour of characters as text. `thrust-patterns` maps that look like a sample |
| L2 | `thrust-app` optional main loop (`076-app.md`). `thrust-graph` render graph. `thrust-shader` Slang. `thrust-asset` loading. `thrust-reflect` type data. `thrust-navigation` ways and crowds. `thrust-ui` menus |
| L2 to L3 | `thrust-scene` scene description, shared by all renderers. `thrust-raster` CPU side, passes and shader formulas of the raster renderers |
| L3 | `thrust-render`, `thrust-gl`, `thrust-metal`, `thrust-webgpu`, `thrust-gl-kit`, `thrust-rt`, `thrust-upscale`, `thrust-audio`, `thrust-video`, `thrust-physics`, `thrust-animation`, `thrust-net`, `thrust-xr`, `thrust-voxel`, `thrust-agent`, `thrust-reload` |
| L3 to L4 | `thrust-character` third-person person from animation and physics. `thrust-world` shows entities in any renderer |
| L4 | `thrust` facade with features and prelude |
| Binaries | `thrust-cook` asset cooker, `thrust-mcp` agent bridge, `thrust-ngx-relay` library that DLSS loads |

`thrust-rt`, `thrust-upscale`, `thrust` and `thrust-cook` do not exist yet. Until then ray tracing and upscaling live in `thrust-render` and `thrust-gpu`, and cooking in `thrust-asset`.

Crates in the same layer do not depend on each other. The exception inside a layer is `thrust-raster -> thrust-scene`. `[dev-dependencies]` may point anywhere, because tests and examples join what a game joins. `tools/check.sh` compares this table with `cargo metadata`. When they exist, `thrust-rt` and `thrust-upscale` add passes through types defined in `thrust-graph`, never through `thrust-render`. `thrust-scene` uses `thrust-asset` and is used by L3. `thrust-raster` uses `thrust-scene` and is used by `thrust-gl`, `thrust-metal` and `thrust-webgpu`. Crates are created when their milestone starts, not before.

## Patterns
| Problem | Pattern |
|---|---|
| Game and engine state | Data-oriented ECS, structure of arrays |
| Extension | `Plugin` that registers systems, components, passes and assets |
| Resource lifetime | Typed generational handles into pools, no reference counting in hot paths |
| Rendering | Declarative render graph compiled to a command plan |
| Simulation to renderer | Extract phase that copies compact render data into a frame snapshot |
| Maps in frame code | `QuickMap` and `QuickSet` of `thrust-core`. The map of `std` only for keys that strangers choose, such as network addresses |
| Frame memory | Bump arena per worker and per frame in flight |
| Alternative vendors | Small trait chosen at start-up, called once per frame (upscaler, physics) |
| Platform differences | `cfg` modules with identical signatures, no trait objects |
| Configuration | Plain structs with defaults |
| Errors | One `Error` of `thrust-core` with a stable code such as `gpu.unsupported`, the part before the point names the origin |

Avoid: inheritance-like trait trees, global mutable state, service locators, `Rc<RefCell>`, string-keyed lookups in frame code, macros where a function works.

## Dispatch
Dynamic dispatch is allowed per system, per pass and per frame. It is not allowed per entity, per draw or per vertex.

## Extension
Planned, not built. It waits until a game needs it. What exists is `076-app.md`, a loop that a game may use, take apart or leave out.
```rust
fn main() {
    App::new()
        .add(DefaultPlugins)
        .add(TerrainPlugin { size: 4096 })
        .run();
}
```
A plugin has an identity, a list of required plugins, and one build function that receives the app. Engine features use the same mechanism as user features. That is the test of whether the interface is sufficient.

## Frame flow
1. Platform events become an input snapshot.
2. Fixed-step simulation runs zero or more times.
3. Variable-step systems run once.
4. Extract writes the frame snapshot (planned).
5. Simulation of the next frame starts while render work builds and submits the graph.

Two frames are in flight by default. Pipelined mode adds one frame of latency and can be switched off for latency-sensitive applications.

## Acceptance
- A check rejects upward or sideways dependencies.
- A headless simulation builds without `thrust-gpu` in its dependency tree.
