# 057 Multiplayer

## Goal
Players far apart share one world. The server decides, the own player reacts at once, and lost packets are not felt. `thrust-net` has the models replication and prediction of `010-headless-and-networking.md`. Lockstep and rollback are in `058-rollback.md`.

## Interface
- `Host::update(now, &mut impl Authority)` runs the ticks that are due: it gives every player's command to the game, calls `step`, and asks `show` for what each player may see.
- `Guest::update(now, &mut impl Forecast)` asks the game for a command per tick and steps the own player at once. When a snapshot arrives, `restore` puts the own player where the server saw it, and the commands since then are stepped again.
- `Shot` is a snapshot: records with a number, a kind and up to 256 bytes. The game writes and reads the bytes, `Quantum` rounds numbers. What `show` leaves out does not reach the player, so hidden things stay hidden from a changed client.
- `Guest::seen` gives the two snapshots around the shown moment and the part between them, for everything that is not foreseen. It lies two snapshots and a tick behind the newest.
- `write` and `letter` carry messages up to 64 KB that arrive once and in order, for chat, doors or loading a level.
- Time comes from the caller, so a match runs in a test as fast as the CPU allows.
- The step of the own player must give the same result in both programs. Round the state in the step as in the snapshot, or every restore looks like an error.

## Links
`Link` sends and receives packets. `UdpLink` is the real one, `LoopNet` connects parts of one program in memory, `Storm` wraps any link and adds delay, jitter, loss and doubled packets from a seed. A browser has no UDP: only the other links exist there.

## How it works
- Joining: the client sends 512 bytes, the server answers with a mark made from the address and a secret, and keeps nothing until the mark comes back. So a false address costs no memory and gets no larger answer. The mark is part of every later packet. A client with another `protocol` gets a short answer with the number of the server and ends as `GuestState::OtherVersion`, so a game can ask for an update. An address has one seat: a program that starts again takes the seat of its old session, which ends with `leave` and `join`, and a late repeat of the old request changes nothing.
- Commands carry their tick. Every packet repeats the last 12, so one or two lost packets change nothing. If a command is still missing, the last one is used again.
- The server tells how many ticks early commands arrive. The client runs up to 10 % faster or 5 % slower until it is two ticks early, and sets its clock anew when it is more than 20 away.
- A snapshot is sent every third tick as the difference from the newest one the player has confirmed. Unchanged records cost nothing, changed ones a bit per byte and the new bytes. It may take 16 packets of 1200 bytes. A larger one is not sent and counted in `PlayerStats::oversized`.
- Every packet confirms the last 33. Messages are sent again after 1.3 round trips.
- The server keeps 32 snapshots and 64 commands per player, the client 32 and 256. Nothing is allocated per tick, only messages are.

## Many players
`Relevance` decides what a player needs to know, inside of `Authority::show`. The game names the things that matter with an urgency (`Need::by_distance`, `Need::ALWAYS` for the own player) and a function that writes one of them. What is not named is hidden.
- Each shot, waiting things gather their urgency. The most urgent ones are written anew until `RelevanceDesc::bytes` are used, all others repeat what the player has, which costs nothing as a difference. So near things are fresh in every shot, far ones in turn, and none waits for ever.
- New things weigh four times as much. A crowd that comes into view is spread over several shots instead of one that is too large.
- Bytes count for one shot. Changes are repeated until the player confirms them, so the line carries them times the shots on their way.

200 players on 600 m by 600 m, all moving, 50 ms and 3 % loss: 21 KB/s for each, no oversized shot, 25 us for a choice (i7-12700K, `tests/crowd.rs`).

## Replays
`Recorder` writes a match, `Replay` shows it. One file holds any mix of two things:
- Shots, whole ones at times and differences between them. `Replay::seen(moment)` gives the two shots around a moment, like `Guest::seen`, forwards, backwards or by a jump. A game shows them with the code it has for other players.
- Commands and hashes for games that calculate the same on every machine (`058-rollback.md`). `Replay::events` returns them in order, the game steps with them and compares.

`Recorder::bytes` and `clear_written` let the game write the file while it plays. A file that ends in the middle opens up to its last whole part, damaged ones are refused or end early.

## Safety
Sizes, numbers and rates from the network are checked, a damaged packet is dropped. Commands too old or more than 64 ticks ahead are ignored. Plain links are not encrypted: who can read them on their way can also write false ones. `Sealed` of `059-sealed-links.md` closes them.

## Measured
i7-12700K, example `online`: two programs over UDP on one PC, 100 ms and up to 10 ms jitter each way, 5 % loss, 60 ticks a second. 0 of 288 compared places of the own player were wrong. The client needs 5.7 us a tick, 79 us in 99 % when it replays, and allocates nothing after the start. The server needs 42 us a tick for one player and 301 things, three quarters of them moving. 50.5 KB/s go down and 4.1 KB/s up.

## Acceptance
- Tests: 60 s of play with two players, 100 ms, 20 ms jitter and 5 % loss stay in step in 99 % of all snapshots. A push by the server is corrected within a second. Others move without jumps. Messages survive 25 % loss. Rubbish from strangers and damaged packets from players do no harm.
- 200 players stay in the packet limit, hidden things leave, a replay gives the same hashes, and any moment of it equals what was recorded.
- `cargo run --release -p thrust-net --example online` starts a server and a second program and fails when they are out of step. `--delay`, `--jitter` in ms, `--loss` in percent, `--seconds`.
