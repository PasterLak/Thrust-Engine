# 009 Quality

## Budgets
Reference machine: RTX 3060 Ti, Windows 11, release build. These are targets, not results. M0 records the CPU model and M1 confirms or corrects each number.

| Metric | Target |
|---|---|
| Empty frame, CPU | under 0.2 ms |
| Steady-state heap allocations per frame | 0 |
| Integrate 1 million entities, one thread | under 1 ms from cache (0.8 measured), under 1.6 ms from RAM (1.5 measured, limited by memory bandwidth) |
| Schedule overhead, 100 empty systems | under 50 us |
| Cached 50-pass graph, CPU | under 0.3 ms |
| 100 000 visible instances, CPU render work | under 1 ms |
| Same scene at 1440p, GPU, raster | under 6 ms |
| Incremental build after a leaf crate edit | under 3 s |
| Headless process with an empty world, private memory | under 10 MB |
| Each additional empty world | under 256 KB |
| ECS storage for 1 million entities, above raw component size | under 13 bytes per entity (12.2 measured with 24-byte entities) |
| Windowed empty app, RAM allocated by the engine, without the driver | under 32 MB |
| Memory growth over a one-hour steady run | 0 |

## Memory
- `MemoryReport` of `thrust-core` holds a row for each owner: bytes, the highest value seen, growth since the last report and an optional limit. `World::report` and `report` of the raster renderers fill in theirs. A game adds the others between `begin` and `finish` with `add`, or in `Project::memory` for an agent, from the `bytes` or `memory` that the caches, meshes and mixers of the engine tell. The peak is that of the moments somebody asked.
- `thrust-render` has no rows yet, `Gpu::reserved_memory` gives its sum.
- Every pool, cache and queue has a configured limit and a defined behaviour when full.
- Nothing is reserved for a feature that is not used. Buffers start small and grow at safe points, never during a frame.
- CPU copies of meshes and textures are released after upload unless the project asks to keep them.
- Prefer indices of 32 bits or fewer to pointers, quantized data to full floats, and memory-mapped data to copies.
- Component size is visible in the project catalogue, and padding is reported.
- When speed and memory conflict, the faster option must show a measured gain and stay within the memory budget. Otherwise the smaller one wins.
- Memory regressions block a change in the same way as time regressions.

## Tests
| Kind | Purpose |
|---|---|
| Unit and property | Logic, data structures |
| Miri | `thrust-jobs` and `thrust-ecs`, `bash tools/miri.sh`, with Tree Borrows because `crossbeam-epoch` breaks the older model, and without the test `steady`, which only counts allocations |
| GPU offscreen | Validation clean, golden images with tolerance |
| Pictures | `bash tools/pictures.sh keep` before a change to the renderer, `bash tools/pictures.sh` after it. Runs the examples that check themselves and names each picture that differs by more than 1 of 255. `PICTURES_LIMIT` is the time of one example in seconds, 60 by default. One that needs longer, because it compiles its pipelines for the first time, gets a second try with four times as much |
| Scenario | Whole project behaviour, spec 006 |
| Replay | Determinism by state hash |
| Damage | Readers of files, packets and texts, `thrust_counting::harm`, see below |
- Development builds keep line numbers for traces, and dependencies have no debug symbols, because full symbols filled 60 GB. For a debugger set `CARGO_PROFILE_DEV_DEBUG=full`.
- Everything that reads a file, a packet or a text is tested with `thrust_counting::harm` or `harm_text`: the same damaged copies of a good sample in each run, with a limit for one allocation. A reader answers damage with an error, it never panics and never asks for more memory than the file justifies. A failure prints the round, which repeats it.

## Benchmarks
`bash tools/bench.sh` runs the CPU benchmarks alone on the PC and compares them with the kept numbers of the same processor in `tools/lib/bench/`. A regression over 5% beyond noise blocks a change unless a decision accepts it.
- A benchmark is an ignored test named `bench_...` that calls `thrust_counting::bench` (one step, repeated) or `bench_fresh` (a scene made anew for each run, so that the work is the same every time). It checks that its scene does what the name says, where that is not obvious: things added to `RigidBodies` sleep until they are released.
- Every benchmark gives time, heap allocations and the peak of the memory. The least time of three separate runs counts, a suspect gets three more. Allocations and memory may grow by 2%.
- The benchmark `machine` never changes. The times are divided by its change, because one PC runs a few percent faster or slower from hour to hour.
- `bench.sh keep` stores new numbers: after a gain, or after a loss that a decision accepts. `bench.sh all` prints every number. Both take names of crates.
- `rapier3d` allocates on its own in every step in which bodies move, from about 16 times with 200 of them to about 510 times with 1000 falling crates. This is the one known exception to the budget.

GPU numbers come from timestamps, with fixed resolution and camera.

## Code style
- No comments. If code needs explaining, rename, split, or introduce a type. Reasons go into specs.
- Units and spaces are visible in types or names: `Seconds`, `world_position`.
- Functions do one thing. Files stay under 500 lines.
- `unwrap`, `expect` and panics are for tests. Engine code returns errors.
- `unsafe` is denied by the workspace and allowed only in modules with a row in `safety.md`. `check.sh` compares both.
- Public items are minimal. A type is public only if a user needs it.
- Generic code is kept thin over non-generic functions to protect compile time.

## Dependencies
Few, maintained and permissively licensed. Each has a reason in `decisions.md`. `deny.toml` lists the accepted licences. `check.sh` checks them, wildcards and sources when `cargo-deny` is installed. `cargo deny check advisories` needs the network.
