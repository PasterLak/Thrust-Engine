# 018 Dynamic scene

## Goal
Meshes, materials and instances come and go while a scene runs, with a fixed memory limit, no wait for the GPU and no leak.

## Design
- `SceneDesc::room` reserves places: instances, meshes, mesh parts, materials, megabytes for geometry and structures, megabytes uploaded per frame. Without room nothing is reserved and nothing can be added. A third of the megabytes holds geometry, the rest acceleration structures.
- `Renderer::add_mesh`, `add_material` and `add_instance` return ids that work wherever the index of a loaded mesh, material or instance works. The upper 32 bits count reuses of the place, so an old id is refused instead of meaning something new.
- `SceneDesc::later_flags` names the `MaterialFlags` that materials added later may use, so a renderer prepared for fewer flags takes a scene with room for materials. Without it such a scene needs all flags. `add_material` refuses others with `render.features`.
- `remove_instance` also takes instances of the loaded scene. Their place is not used again.
- `remove_mesh` is refused while instances use the mesh. A removed material must not be used by a mesh any more, this is not checked.
- What is added is visible in the next `render`. Vertices are copied and the structure is built in that frame, before the top level.
- Errors: `render.room` when a table is full, `gpu.pool_full` when the megabytes are used, `gpu.pool_busy` when the upload limit of this frame is reached. After the last one the caller tries again in the next frame.
- New materials may use only textures that the loaded scene knows. To have others ready, list them in a material of the scene: until something needs them they cost their 128 pixel tail.
- The records live in the tail of the buffers of the loaded scene. Only changed records are uploaded.
- Memory of a removed mesh is given back two frames later, when no frame in flight can read it. Free neighbours merge.

## Limits
- Added meshes are always traced, never drawn by the raster path, and their structures are not compacted.
- Flexible and skinned meshes belong to the loaded scene. Keep hidden actors ready (`guide(instance, None)`), a resting one costs no frame time.
- `load_scene` first gives back everything of the scene before it, so two scenes are never in memory together. After a failed load there is no scene. `unload_scene` does the same without a new scene.
- What is created between `Gpu::open_scope` and `close_scope` lies in memory blocks of its own and is freed at once with `release_scope`. Only one scope is open at a time.

## Cost
RTX 3060 Ti and i7-12700K, 1000 instances added and 1000 removed every frame, 8000 alive, a new mesh every 10 frames: 0.19 ms of CPU time for the whole frame, 0.44 ms in the slowest one, 0.012 ms of GPU time for copies and 0.034 ms for builds.

## Acceptance
`cargo run --release -p thrust-render --example spawning -- --validation`: a spawned scene looks like the same scene loaded at once, memory stays constant under churn and over 20 loads, no validation messages.
