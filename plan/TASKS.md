# Tasks

Format: state, id, specs, work, acceptance. States: space open, `~` active, `x` done. Edit states with `tools/task.sh`.

## M0 Foundation
- [ ] M0.1 | 001, 009 | Create the Cargo workspace with shared lints, profiles and rustfmt settings, and `thrust-core` as the only crate | `check.sh` and `test.sh` pass
- [ ] M0.2 | 001 | Add a tool that verifies crate layers from `cargo metadata` and call it in `check.sh` | An upward dependency in a fixture fails
- [ ] M0.3 | 001, 009 | Generational handles and typed pool | Property tests against a model, Miri clean
- [ ] M0.4 | 001, 009 | Frame arena with reset per frame | Miri clean, benchmark against the global allocator
- [ ] M0.5 | 001, 006 | Error type with stable codes and structured log events | Repeated events are folded in a test
- [ ] M0.6 | 009 | Benchmark harness and `bench.sh` with stored baselines, allocation counting and tagged memory with peaks | A planted slowdown and a planted memory increase are both reported
- [ ] M0.7 | 009 | `cargo deny` configuration and CI on Windows | CI passes on a clean clone

## M1 GPU bring-up
- [ ] M1.1 | 002, decisions | Compare `ash` and `vulkanalia` for ray tracing and current extension coverage, confirm D2 | Decision recorded
- [ ] M1.2 | 007 | Window, event loop and input snapshot in `thrust-platform` | Resize, minimize and close work
- [ ] M1.3 | 002 | Instance, device selection, `GpuCaps`, validation routed to structured errors | Capabilities print as JSON
- [ ] M1.4 | 002 | Memory, buffers, images, deferred destruction by timeline | No leaks reported at shutdown
- [ ] M1.5 | 002 | Swapchain, replaceable frame pacer, two frames in flight | 1000 frames with resize, zero validation messages
- [ ] M1.6 | 002, 006 | Offscreen target, triangle in Slang, PNG capture, golden comparison | Golden test passes without a window
- [ ] M1.7 | 009 | GPU timestamps and first measurement of the budgets | Budgets confirmed or corrected in spec 009

## M2 World and app
- [x] M2.1 | 005 | `thrust-jobs`: work stealing, parallel loops, ordered reductions, job graph | Miri clean, no allocation in steady state
- [x] M2.2 | 005 | `thrust-ecs`: world, queries, commands, families, schedule | Model test, one and many workers give one hash, faster than `bevy_ecs`
- [ ] M2.3 | 005 | Replace `thrust_core::parallel` with `thrust-jobs` in `thrust-asset` and `thrust-gpu` | No thread is started outside the job system except for I/O
- [ ] M2.4 | 001, 005 | `thrust-app`: plugins and fixed step over the schedule | Headless sample within the memory budget

## M3 Render graph
- [x] M3.1 | 003 | `thrust-graph`: compiler, transient memory, executor, and all passes of `thrust-render` on it | Compiler tests without a GPU, cached 50-pass graph within budget, ThrustVillage without validation messages
- [x] M3.2 | 002 | Reload Slang shaders while a project runs | An edited shader shows without a restart

## M4 GPU-driven raster
- [x] M4.1 | 004 | Clusters, two-phase culling and a visibility buffer, dense meshes traced, used in ThrustVillage | Same image as tracing alone, faster in ThrustVillage, 100 000 instances measured

## M5 Agent tooling
- [x] M5.1 | 005, 006 | `thrust-reflect`, exact world snapshots and state hashes | A restored world and a replay in a new process give the same hash
- [x] M5.2 | 006 | `thrust-agent`: info, query, change, time, see, state over a loopback socket | Default answers under 2 KB, strangers without the token get no answer
- [x] M5.3 | 006 | `thrust-mcp`: seven tools, start, attach and stop a project | A test plays the headless sample through the bridge
- [ ] M5.4 | 006 | Scenarios as ordinary tests with saved evidence | A failing scenario prints one report with working paths
- [ ] M5.5 | 006 | Exploration with random and guided input | Planted invalid numbers, stuck states and lost entities are found and replay
- [ ] M5.6 | 006 | Use the interface in ThrustVillage, with pictures from the GPU | An agent walks through the village and compares pictures
- [ ] M5.7 | 006 | Reference task with planted bugs of graded difficulty | An agent finds and fixes them through the interface only

## M8 Hot reload
- [x] M8.1 | 007 | `thrust-reload`: project code as a library, types moved by field name | 100 reloads keep the state hash and world memory, a changed layout keeps its values

## Later, requested by the owner
- [x] X.1 | 008 | Texture streaming: the GPU records the mip level each texture needs, a fixed-size pool loads and evicts mips | A scene with 8 GB of textures runs in a 2 GB pool without visible gaps
- [ ] X.2 | 011, 013 | VR view through `thrust-xr` | ThrustVillage in stereo at the headset rate
- [ ] X.3 | 013 | Cloth self-collision | A folded flag does not pass through itself
