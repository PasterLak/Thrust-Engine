# ThrustEngine

Code-only Rust engine framework (games, apps, simulations). Vulkan with ray tracing first, a simpler raster renderer for old PCs and phones on OpenGL (`specs/022-opengl.md`) and for Macs on Metal (`specs/026-metal.md`), both on shared code (`specs/027-shared-raster.md`), Windows first, portable by design. No editor or GUI tooling.

Core purpose: extreme optimization. Lowest possible CPU time, GPU time and memory use decide every design choice.

## Hard rules
- Everything in the repository is in English.
- No comments in code: no `//`, `///`, `//!`, `/* */`, and no `#` comments in scripts or TOML. Only shebangs are allowed. Use names, types and specs instead. `check.sh` enforces this.
- Reasons for `unsafe` go in `specs/safety.md`, never in code.
- Crates depend only on lower layers (`specs/001-architecture.md`).
- No Vulkan types outside `thrust-gpu`, no OpenGL types outside `thrust-gl` and `thrust-gl-kit`, no Metal types outside `thrust-metal` and the feature `metal` of `thrust-platform`, no WebGPU types outside `thrust-webgpu` and the feature `webgpu` of `thrust-platform`. No platform-specific FFI or `cfg` outside `thrust-platform` and the crates named here, files, sockets and threads of `std` are fine.
- No heap allocation per frame in steady state. No performance claim without a benchmark.
- Use as little RAM and VRAM as possible. Every cache, pool and buffer has a fixed limit, an owner and a measured reason (`specs/009-quality.md`, Memory).
- Simulation code never depends on window, GPU or audio. It must run headless (`specs/010-headless-and-networking.md`).
- No new dependency without an entry in `specs/decisions.md`.
- Commit only when the user asks.

## Workflow
1. `bash tools/ctx.sh` shows repository state and the next task.
2. `bash tools/task.sh start <id>`, then read only the spec sections that task names.
3. Behaviour or public API not covered by a spec: update the spec first.
4. Implement the smallest change that meets the acceptance criterion, with tests.
5. `bash tools/check.sh` and `bash tools/test.sh` must pass.
6. Keep `README.md` true: update it in the same commit when a feature, requirement, crate, benchmark number or roadmap item it mentions changes. List only what works, and take numbers from a fresh benchmark. After a visible rendering change, retake its pictures (`docs/media/README.md`).
7. `bash tools/task.sh done <id>`.
8. After a push to `main`: `bash tools/ci.sh` waits for the checks on GitHub and names what failed. Fix that before anything else.

## Parallel work
- `main` always passes `check.sh` and `test.sh`. Never commit unfinished work to it.
- When several agents work at once, each one uses its own branch and folder: `bash tools/worktree.sh add <name>` creates both next to the repository.
- Rebase on `main` before merging, run the checks again, then merge. Never force-push `main` or discard changes you did not make.
- Every program that uses the GPU runs through `bash tools/gpu.sh`, from any worktree or project. `share` is for pictures, tests and validation, and several run at once. `measure` is for timings and runs alone. Build first, keep a turn under a minute, and do not hold a turn while compiling.
- Never commit build output, caches, SDKs, downloaded assets, logs or secrets. `.gitignore` covers the known ones.

## Token economy
- Run tools through the Bash tool. `bash` from PowerShell may resolve to WSL.
- Prefer `tools/` over raw commands: output is short, full logs go to `.cache/logs/`. Grep a log, never read it whole.
- `bash tools/spec.sh <id>` lists headings, `bash tools/spec.sh <id> "<heading>"` prints one section. Do not read all specs.
- `bash tools/outline.sh <path>` before opening a source file, then read only the needed lines.
- Never read `target/`, `Cargo.lock`, generated bindings or binary assets.
- Third time you repeat a command sequence, make it a tool: `bash tools/new-tool.sh <name> "<purpose>"`. Extend an existing tool before adding one. Tools are nearly silent on success and capped on failure. Run `bash tools/selftest.sh` after changing one.
- Keep source files under 500 lines and specs under 150.
- Reports: result, files touched, open issues. No code dumps, no narration.

## Agents
Use one only when the user asks for it or for delegation. Definitions are in `.claude/agents/`.
`architect` specs and API design | `implementer` ordinary code | `gpu` Vulkan, shaders, ray tracing, upscaling | `perf` measurement and optimization | `reviewer` read-only review | `runner` cheap command execution and log triage

## Map
`specs/INDEX.md` design | `specs/decisions.md` choices and open questions | `specs/research.md` papers by topic | `plan/` roadmap and tasks | `tools/` scripts, listed by `bash tools/help.sh`
