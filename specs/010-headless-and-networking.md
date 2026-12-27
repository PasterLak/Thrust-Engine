# 010 Headless and networking

## Goal
The same project code runs as a client or as a dedicated server. Multiplayer can be added later without changing the simulation.

## Headless
- Headless is a composition, not a flag checked at run time: `App::play` or `App::serve` of `076-app.md` instead of `run`, without the feature `window`.
- A headless binary links no window, GPU, shader, audio or upscaling crate. It needs no display, GPU or Vulkan loader.
- Gameplay plugins separate simulation from presentation. The simulation part never refers to presentation types.
- The clock has two modes: fixed rate for servers, which sleeps between ticks, and as fast as possible for tests and training.
- One process can host many independent worlds that share workers and read-only assets. This is why global mutable state is forbidden.
- Servers load cooked packages without textures and other presentation data.
- Shutdown is orderly through `Stop`. Signals of the system do not set it yet. Tick time, memory and world counts are available as metrics.

The agent protocol is optional here too. Headless mode does not depend on the `agent` feature.

## Multiplayer foundations, required from M2
- Input enters the simulation only as per-tick commands, whether local, recorded or remote.
- Every tick has a number. State can be snapshotted, restored and hashed.
- Entities that cross the network use a network id, never the local index.
- Components opt in to replication through reflection.

## Networking, M11
`thrust-net` in L3 offers several models over one foundation of numbered ticks, commands, snapshots and hashes. A project picks one with a plugin. Gameplay systems do not change.

| Model | Sent over the network | Fits | Needs |
|---|---|---|---|
| Replication | State, from an authoritative server | Sandbox, cooperative, many players | Relevance filtering |
| Prediction | Commands up, state down, client replays on error | Shooters, VR | Snapshot of predicted entities |
| Lockstep | Commands only | Strategy with thousands of units | Full determinism |
| Rollback | Commands only, replays past ticks | Fast games with few players | Full determinism, cheap snapshots |

Replication is the default and is built first, then prediction, lockstep and rollback. Unused models are not linked. All four exist, see `057-multiplayer.md` and `058-rollback.md`.

- State is delta-compressed against the last acknowledged state, quantized, and filtered by relevance to each client.
- Voice and other things that are worthless when late go as murmurs, `068-voice.md`.
- Lockstep peers exchange state hashes. A mismatch ends the match with its tick.
- Lockstep hides nothing from a modified client. Projects that need secrecy use an authoritative model.
- Transport is behind a small interface, with unreliable and reliable channels, encryption and a loopback version for tests.
- All received data is untrusted: sizes, rates and values are validated, and tests send random packets.
- Tests simulate latency, jitter and loss with a fixed seed.

## Acceptance
- The dependency check rejects presentation crates in the headless sample.
- The headless sample runs on a machine without a GPU.
- The same input recording gives the same state hash in headless and windowed runs.
- 100 small worlds in one process meet the budgets in spec 009.

## Many bodies on several cores
- `RigidBodies::use_cores(count)` steps bodies on that many threads, with the feature `cores` of `thrust-physics`. Without the feature more than one is refused with `physics.cores`. Browsers stay on one.
- The result has the same bits for any number of cores, tested with 1, 2 and 5. A server and its players may choose differently.
- Piles of ten moving boxes, one frame of two steps, Intel Core i7-12700K, `cargo test --release -p thrust-physics --features cores --lib cores::tests::cost -- --ignored --nocapture`:

| Boxes | 1 core | 4 cores | 8 cores |
|---|---|---|---|
| 100 | 0.20 ms | 0.21 ms | 0.25 ms |
| 1000 | 1.58 ms | 0.94 ms | 0.95 ms |
| 5000 | 10.3 ms | 3.8 ms | 3.6 ms |
| 20000 | 36.6 ms | 22.5 ms | 18.2 ms |

Leave it at one core for some hundred bodies, use four from a thousand on.
