# Roadmap

Each milestone ends in something that runs and is measured. Tasks are written in `TASKS.md` when a milestone is next, not earlier. From M6 on the work was done as single tasks with an X number, so those milestones have no tasks of their own, and their exit checks are still open.

| Milestone | Outcome | Exit check |
|---|---|---|
| M0 Foundation | Workspace, gates, core types, benchmark harness | Checks and tests pass, layer rule enforced |
| M1 GPU bring-up | Triangle in a window and offscreen, with capture | Zero validation messages, golden image test |
| M2 World and app | ECS, jobs, plugins, fixed step, protocol v0, headless server mode | ECS exit test, replay hash equal for 1 and N workers, headless sample within memory budget on Windows and Linux |
| M3 Render graph | Graph compiler, bindless, Slang with hot reload | 50-pass graph within budget |
| M4 GPU-driven raster | Cooked meshes, culling, PBR, temporal contract, native TAA | 100 000 instances within budget |
| M5 Agent tooling | MCP bridge, scenarios, snapshots, describe view, exploration | Agent finds and fixes planted bugs of graded difficulty through the interface only |
| M6 Ray tracing | Acceleration structures, shadows, reflections, GI, path tracer | Error threshold against the path tracer |
| M7 Upscaling | Provider interface, DLSS, Ray Reconstruction | Provider switch at run time, fallback without the DLL |
| M8 Hot reload | Project code reloaded as a DLL | 100 reloads without a crash |
| M9 Framework breadth | Text, 2D shapes, audio, physics, animation | Small samples for the voxel, shooter, strategy and application profiles |
| M10 Portability | Linux | Same scenarios pass on both systems |
| M11 Multiplayer | `thrust-net`: replication, prediction, lockstep, rollback | Shooter sample playable under simulated latency and loss, strategy sample keeps equal hashes on Windows and Linux |
| M12 VR | `thrust-xr`: OpenXR, two eyes, foveation | VR sample holds the headset refresh rate |

## Order
Offscreen capture is in M1 and the protocol starts in M2, so agents can verify all later graphics work. M5 comes before ray tracing for the same reason. Temporal data is in M4, so DLSS in M7 needs no renderer changes.

## Main risks
| Risk | Response |
|---|---|
| ECS consumes the schedule | Fixed exit test and a ready alternative |
| Scope growth | Nothing enters a milestone without an exit check |
| DLSS on Vulkan is limited or restricted by licence | Interface first, native upscaler always works |
| Compile time | Small crates, thin generics, measured budget |
| Undefined behaviour | `unsafe` in few crates, Miri, safety register |
