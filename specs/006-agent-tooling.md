# 006 Agent tooling

## Goal
An agent can run a project, see what happens, change it, and prove a result, cheaply in tokens and without a screen.

## Principles
- Text first, images on request.
- Small answers by default: counts, summaries and limits. Detail is requested explicitly.
- Same run, same answer. Every session can be replayed.
- Compiled in only with the `agent` feature. A release build has no port, no strings and no cost.

## Run modes
| Mode | Window | GPU | Clock |
|---|---|---|---|
| Interactive | yes | yes | real |
| Offscreen | no | yes | stepped or real |
| Headless | no | no | stepped, as fast as possible, or fixed rate (spec 010) |

## Protocol
JSON lines over standard input and output, or a loopback socket protected by a per-session token. Commands:

| Group | Commands |
|---|---|
| Time | pause, step N, run until condition, set speed |
| Observe | query entities by component and filter, get resource, scene summary, events since a cursor |
| Act | send input, spawn, set component, load scene |
| See | screenshot, capture any graph resource, region crop, compare to golden, describe view |
| State | snapshot, restore, diff two snapshots, state hash |
| Measure | frame stats, pass timings, allocations, budget report |

`describe view` lists visible entities with screen rectangle, distance and coverage. It answers most questions about a picture for far fewer tokens than the picture.

## MCP bridge
`thrust-mcp` exposes the protocol as a small set of MCP tools and starts and stops the project process. It holds no engine logic. Few tools with clear parameters are better than many, since every tool definition costs context.

## Scenarios
```rust
#[scenario]
fn player_reaches_door(run: &mut Scenario) {
    run.load("level_one").seed(7);
    run.hold(Key::W, 120);
    run.expect_near("player", "door", 1.5);
    run.expect_image("door_view", 0.01);
}
```
Scenarios are ordinary tests. A failure saves the seed, the input recording, the last snapshot and a screenshot, and prints one short report with their paths.

## Exploration
A random or guided input driver runs a game faster than real time and searches for crashes, invalid numbers, entities out of bounds and stuck states. Each finding becomes a replayable recording.

## Errors
Every engine error has a stable code, one sentence, the relevant identifiers and a suggested fix. Repeated errors are folded with a count.

## Project knowledge
A command prints a compact catalogue of components, systems, plugins and events registered in a project, so agents do not rediscover them from source.

## Acceptance
- An agent completes a reference task (find and fix a planted gameplay bug) using only this interface.
- Default answers stay under 2 KB.
- A recording replays to the same state hash.
