# 000 Vision

## Goal
A very fast Rust framework for real-time 3D software, driven entirely by code. The same core runs a game, a tool-like application or a headless simulation.

## Core
Extreme optimization is the reason this engine exists. CPU time, GPU time, RAM and VRAM are all budgeted, measured and defended. A feature that cannot meet its budget is redesigned or left out.

## Principles
1. Speed comes from data layout and doing less work, then from parallelism, then from micro-optimization.
2. Pay for what you use. A simulation links no renderer. A release build contains no agent tooling.
3. One obvious way to do each thing. Agents and people both work faster with a small, regular API.
4. Everything observable. Any state a person could see on screen can also be queried as text.
5. Everything reproducible. Same build, seed and inputs give the same simulation.
6. Memory is a budget, not a leftover. Compact data is also faster data.
7. Headless is a first-class way to run, for servers, tests and simulations.
8. Portable by construction, Windows and Vulkan first in practice, OpenGL for old PCs and phones.

## Users
- Game developers writing Rust.
- AI agents that write, run, inspect and test projects without a person watching.
- Developers of multiplayer games who need a small, cheap dedicated server.
- Authors of visual applications and simulations.

## Non-goals
- A visual editor or any engine GUI.
- A scripting language or visual scripting.
- Graphics interfaces other than Vulkan, OpenGL and Metal.
- Consoles. The design should not block them, but nothing is built for them. Browsers get the raster renderer on WebGL 2 (`041-web.md`).
- The same picture everywhere. GPUs without Vulkan 1.3 and the features in spec 002, and phones, get the simpler renderer of spec 022.

## Success
- The budgets in spec 009 hold on the reference machine.
- A new plugin crate needs no change to existing crates.
- An agent can build a small game from a text brief, prove it works through scenarios, and never need a person to look at the screen.
