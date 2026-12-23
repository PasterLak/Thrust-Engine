# ThrustEngine

A code-only, Vulkan-first engine framework in Rust for games, applications and simulations. No editor. Built so AI agents can develop, run, observe and test projects without a human looking at the screen.

Status: early. A ray-traced vertical slice works (`crates/`), shown by the ThrustVillage demo in a sibling folder. ECS, jobs, render graph, audio, networking and DLSS are planned and not written.

- Rules for contributors and agents: `AGENTS.md`
- Design: `specs/INDEX.md`
- Plan: `plan/ROADMAP.md`, `plan/TASKS.md`
- Scripts: `bash tools/help.sh`

Requirements today: Windows 10/11 x64, Rust stable (MSVC), Git Bash, Python 3.11+. `bash tools/setup-sdk.sh` installs the Vulkan SDK with `slangc` into `third_party/`. `bash tools/doctor.sh` reports what is missing.
