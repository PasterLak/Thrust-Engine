# 006 Agent tooling

## Goal
An agent can run a project, see what happens, change it, and prove a result, cheaply in tokens and without a screen.

## Principles
- Text first, images on request.
- Small answers by default: counts, summaries and limits. Detail is requested explicitly.
- Same run, same answer. Every session can be replayed.
- Pay for what you use. A project adds `thrust-agent` as an optional dependency behind its own `agent` feature, so a release build has no port, no strings and no cost.

## Parts
| Crate | Role |
|---|---|
| `thrust-reflect` | `reflect!` describes a type once. `Registry` reads, changes and saves registered components and resources. A patch with one field writes this field in place (10 ns), one with several fields works on a copy (about 500 ns), so a mistake in it changes nothing |
| `thrust-agent` | `Project`, `Setup`, `Agent` and the commands below |
| `thrust-mcp` | Program that offers the commands as MCP tools and starts and stops the project |

A project implements `Project`: its world, one fixed step with an input value, and optionally a camera, a picture, system names and measures. State that is not in the world, such as a physics scene, is rebuilt in `Project::restored`.

## Run modes
| Mode | Window | GPU | Call |
|---|---|---|---|
| Interactive | yes | yes | `Agent::frame` once per frame with the live input. It runs the fixed steps |
| Headless | no | no | `Agent::serve`, which steps only when asked or resumed (spec 010) |

Both start paused unless `Setup::running` is set. When a client leaves, speed, held input and pause return to the setup.

## Protocol
JSON lines over a loopback socket. Standard output stays free for the project. The project picks a free port, creates a random token and writes both to an endpoint file: the path in `THRUST_AGENT`, or a file in the `thrust-agent` folder of the temporary directory. The first line of a client is the token. One client is served at a time, a line holds at most 1 MB, and the file is removed at an orderly exit.

A request is `{"do": command, "id": any, ...}`, an answer `{"ok": ...}` or `{"error": {"code", "message"}}`.

| Command | Does |
|---|---|
| `info` | Catalogue of components, resources, systems, the input type and the length of a step. Step times and measures. Memory of each owner, its peak and its growth since the last question. Events since a cursor. `broken`: numbers that are NaN or infinite, with their paths |
| `query` | One entity, one resource, or a search with components, conditions, distance and paging |
| `change` | Spawn, set, remove, parent, despawn, change resources |
| `time` | Step a number of times or until conditions hold, pause, resume at a speed, hold an input |
| `see` | `view` in text, or a picture as PNG with region, smaller width and comparison |
| `state` | Hash, save, load, diff, record, stop, replay |
| `quit` | Orderly exit |

- An entity is written `12v0`, or as a component that only one entity has, such as `Player`.
- `Setup::notes(&[("Rules.reach", "metres")])` gives types and fields a unit or a meaning, shown by the catalogue up to 900 bytes. A note for a field that does not exist is named in `notes_without_a_field`.
- Conditions: `Health.points < 20`, `Player.Position.x > 3`, `Score.points >= 5`, `count(Enemy) = 0`, `distance(Player, Door) < 1.5`. A list means all of them.
- Lists stop at 1700 bytes or at the row limit, `more` counts the rest and `cut_by` names which of the two it was. `bytes` and `limit` change that.
- A step request ends after 20 seconds of real time by default and 50 at most.
- A field that a command does not know is an error that names the known ones, so a typing mistake never does something else.
- `set` changes only the given fields. If one value is refused, none is applied.

`view` lists entities with screen rectangle, distance and coverage, from the bounding spheres given in `Setup::bounds`. It answers most questions about a picture for far fewer tokens. It ignores occlusion.

## State
- A snapshot holds every entity with its id and row order, all registered components and resources, and the run counter that seeds `RandomStream`. An unregistered component is an error, an unregistered resource is kept as it is and named in the answer.
- `Local` values of systems are not saved. State that matters belongs in the world. After loading, everything counts as changed.
- Up to 8 states and 512 MB stay in memory. With `file` a state is also written to the folder in `Setup::folder`, `.cache/agent` by default, and a later process can load it.
- A recording holds a snapshot, every input, every change made by the agent and a state hash each 64 steps. Replay reports whether the hashes match and between which steps they first differ. It ends at 64 MB.

## Scenarios
`Scenario::run(name, setup, project, |play| ...)` is an ordinary test of a whole project without a window or a port. `hold` keeps an input for a number of steps, `until` holds it until conditions are met and fails after the given number of steps, `expect` checks conditions, `looks_like` compares a picture with a kept file, `ask` takes any request of the protocol, `world` is there to read.
- Steps are counted, never seconds, so a slow machine gives the same result.
- A failed condition names the value that was found. Errors of a step and panics, `assert!` included, end the scenario the same way.
- A failure writes a recording, the last state and, if the project draws, a picture to `Setup::folder` and returns one `Report` with their full paths. A step that failed or panicked is in the recording, so a replay meets it again. Success writes nothing.
- The first picture of a scenario fails and names the file to look at and keep.

## Exploration
`play.explore(&Search { .. }, |random, world| input)` inside a scenario plays on its own, as fast as the steps run. The closure gives the next input, at random or guided by what it reads in the world, and each input is held for a random number of steps up to `hold`. The same `seed` plays the same way.
- It ends as a failure, with the evidence of a scenario, at a failed step, a panic, a number that is not finite in any registered component or resource, an entity whose centre leaves `area`, or a value in `moves` that stays the same for `patience` steps.
- Everything is looked at each `every` steps (16 by default), which costs a text form of the whole world. `every: 1` names the exact step.
- `over` holds the conditions of a finished game, which end the search without a failure.
- A text field that holds only `NaN` or `inf` counts as a broken number.

## Repair task
`cargo run -p thrust-agent --example repair play <level>` runs a small yard of carriers, depots, chargers and a truck with one planted fault, and states in the event `yard.brief` what a sound yard achieves. Each of the 6 levels is harder to trace: from nothing moves to a fault that first shows after many steps, far from its cause. The faults are in the data of the world, so `change` is enough to repair them.
- The agent may use the commands only, not the source. `repair ask <endpoint file> <request>` sends one request where no MCP is at hand.
- It saves the repaired yard with `file`. `repair judge <state file>` restarts that yard from three sets of places in a new process and checks the brief. Too many crates fail as well, so a yard made easier does not pass.
- Trials on 2027-01-01 with an agent that knew neither the faults nor the source: it repaired one yard alone (level 5) at the first judgement with 28 requests. Before that it repaired all six side by side, where the odd values also stood out by comparison.
- A test proves that each fault breaks the brief, that requests alone repair it, and that no answer on the way passes 2 KB.

## MCP bridge
`thrust-mcp` offers `project` and the commands above as seven tools. It holds no engine logic. Few tools with clear parameters are better than many, since every tool definition costs context. `project` starts a command, attaches to a project that already runs, reads its console output and stops it. Only a project it started is stopped or killed. A picture is returned as an image only with `inline`.

`cargo build --release -p thrust-mcp`, then for Claude Code: `claude mcp add thrust -- <path to thrust-mcp>`. `cargo run -p thrust-mcp --example arena` is a headless sample.

## Events
`EventLog` in `thrust-core` is a bounded log that a project keeps as a resource. Each event has a stable code, one sentence and its step. Repeated events are folded with a count.

## Shaders and code while running
A project that calls `Renderer::reload_shaders` once per frame puts its result into the `EventLog`: names on success, compiler output on failure. An agent edits a `.slang` file, reads `info` for the event and asks `see` for a picture, without a restart. Project code reloads the same way (spec 007).

## Lines and shapes
`Renderer::lines()` collects lines, paths, arrows, axes, boxes, circles and spheres for the next frame of both eyes, then forgets them. Widths are pixels, edges are smooth, and parts behind a surface shine through at 18 %. They are drawn on the finished picture, so no temporal filter smears them.
- Up to `MAX_LINES` (65 536), 32 bytes each. More are left out. The buffers grow in powers of two from 1024 lines and stay.
- Until the first line there is no pipeline, buffer or pass. Later frames without lines have no pass.
- `cargo run --release -p thrust-render --example debug_lines -- --validation` checks all of this.

## Costs
i7-12700K, release build, 100 000 entities with two components, `cargo run --release -p thrust-agent --example measure`, median of 15 runs, 2026-12-24.

| Operation | Time |
|---|---:|
| `Agent::frame` without a request | 9 ns |
| Save, 2.8 MB | 2.5 ms |
| Load | 6.4 ms |
| State hash | 6.2 ms |
| Search with one condition | 8.2 ms |

## Planned
- **Graph resources.** Capture of any render graph resource and pass timings (spec 003).

## Acceptance
- An agent completes a reference task (find and fix a planted gameplay bug) using only this interface.
- Default answers stay under 2 KB.
- A recording replays to the same state hash in a new process.
