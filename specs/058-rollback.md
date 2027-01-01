# 058 Rollback and lockstep

## Goal
A few players play a fast game with each other without a server. The own key acts after a short fixed delay, and the way through the network is hidden by guesses.

## Interface
- `Peers::new(link, seats, desc)`: two to eight seats with the address of every player, `None` for the own one. All programs list the same seats in the same order.
- `Peers::update(now, &mut impl Rewind)` samples the own `command`, steps the game and corrects it. The caller passes the time, as in `057-multiplayer.md`, and any `Link` works.
- `Rewind::save` and `load` fill and read a `State` of the game's own type: bytes of `thrust-ecs` `World::save`, or a plain clone. `proof` hashes one.
- `Turn` holds the commands of all seats. `again` is true while past ticks are stepped anew: play no sound and start no effect then.
- `PeersDesc::foreseen` ticks may be guessed, 8 by default. **With 0 nothing is guessed or taken back: this is lockstep**, for games with a large state, with a `delay` that covers half the trip.
- `sure_tick` is the last tick that no late command can change. Decide a win only there.

## How it works
- Unknown commands are guessed as the last known one. When the real one differs, the state before it is loaded and all ticks since are stepped again within the same `update`.
- A state is saved only for ticks that can still change. A program that is `foreseen` ticks past the slowest player waits, and `stalled` counts the seconds.
- Every packet repeats all commands the other side has not confirmed, one byte for a repeated one, so a lost packet costs no waiting for a repeat.
- Each program tells how far it is ahead of what it has received. The one further ahead runs up to 10 % slower, so both guess equally much.
- Every 30th tick the players compare the hash of a sure state. When they differ, the match ends as `Split` with the tick.
- Programs meet with random numbers that are part of every packet, so packets of strangers and of an earlier match are dropped.

## What the game has to do
- Equal commands from an equal state must give equal bits. The same program on the same kind of computer does. `sin` and other functions of the system can differ between systems.
- Step fast: a correction may step `foreseen` ticks in one frame.
- `RigidBodies` can be cloned and the clone goes on bit by bit like the original. A game with it keeps a clone per kept tick, or uses lockstep, which loads nothing. A clone copies everything, also terrain that belongs to it, so keep `foreseen` small in large worlds. `foreseen` 0 still saves every 30th tick for the hash: a `State` may be a hash only.
- Hash the places of the bodies for `proof`, not the bytes of `RigidBodies::to_bytes`: equal worlds may list their contacts in another order.

## Limits
- The match ends for all when one leaves or is silent longer than `patience`. No joining later, no spectators.
- Addresses come from the game, or from a room of `060-rooms.md`.
- Every program knows all commands, so hidden things are not safe from a changed program. `059-sealed-links.md` protects only against others.

## Measured
i7-12700K, example `duel`: two players over UDP on one PC, 60 ticks a second, 5 % loss, two ticks of delay, 4 KB of state.

| Each way | Rewinds in 20 s | Ticks stepped again | Longest | Waited | `update`, median and 99 % | Sent |
|---|---:|---:|---:|---:|---:|---:|
| 40 ms, 10 ms jitter | 68 | 82 of 1187 | 4 | 0 s | 2.9 us, 24 us | 2.9 KB/s |
| 100 ms, 20 ms jitter | 68 | 354 of 1179 | 6 | 0 s | 2.7 us, 31 us | 3.4 KB/s |

All sure ticks are the same in both programs, and nothing is allocated after the start.

## Acceptance
- Tests: 60 s with two and four players, 40 ms, 20 ms jitter and 10 % loss give the same states in every sure tick. Lockstep never rewinds. A planted difference is found by both. An end is noticed. Rubbish does no harm.
- `cargo run --release -p thrust-net --example duel` fails when the games differ. `--delay`, `--jitter`, `--loss`, `--foreseen`, `--wait`, `--state` bytes, `--seconds`.
