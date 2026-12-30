# 060 Rooms

## Goal
Players find each other: by a short code over the internet, by a list, or at once in the same network. Packets go directly between them wherever the routers allow it.

## Interface
- `Broker` is a small server program with an address everyone knows. `cargo run --release -p thrust-net --example broker -- --port 7777` is a complete one. It knows rooms, not games.
- `Rendezvous::new(link, broker, protocol, local)` wraps the `UdpLink` of a game and is a `Link` itself. `open` makes a room with 2 to 8 seats, `join` enters one by its `RoomCode`, six letters without 0, O, 1 and I. `ask_rooms` and `rooms` list those that are open to everyone.
- `friends` names the others in the room, each with an `address` that stays the same for the whole match. `Host`, `Guest`, `Peers` and `Sealed` get this address and need no change: `Sealed::new(Rendezvous, trust)`.
- `mesh` in `RoomDesc` connects everyone with everyone, for `058-rollback.md`. Otherwise only the one who opened the room is connected with the others, for `057-multiplayer.md`.
- 128 bytes of `info` describe the room, for example a name and `HostKeys::public`.
- `LanBeacon` and `LanSearch` find games in the same network without a broker. `Reach::ThisComputer` stays on one computer and asks no firewall.

## How it works
- The broker tells each player the address it sees for the others. Both sides then send to each other at the same moment, which opens their routers. In the same network the local addresses are tried too.
- As long as no direct way is known, packets go through the broker, so a match can start at once. If a direct way is found or lost later, only the way changes.
- A direct way is one on which both have heard each other. It is tried ten times a second for five seconds, then once a second, and given up after four seconds of silence.
- `open` and `join` leave the room before. A LEAVE names its room, so a late one cannot close the next room.
- Everyone tells the broker once a second that they are there. After 15 s of silence they are taken out of the room. When the one who opened it goes, the room closes.
- Without the broker a match goes on over its direct ways.

| Routers | Way |
|---|---|
| Both keep one port for all targets, or one has none | direct |
| Same network | direct, over local addresses |
| One uses a port per target, the other keeps one | broker |
| Both use a port per target | broker |

## Safety and limits
- The broker sends a mark of 9 bytes for a question of 256, and everything else only to an address that has shown its mark. Answers carry the mark, so strangers cannot close a room.
- 16 rooms per IP address (`rooms_per_address`), for IPv6 per network.
- 1024 rooms and 256 KB/s of relayed bytes per player by default, 0 turns relaying off.
- A code is not a password: whoever knows or guesses it can enter. The broker is not encrypted, so someone between a player and the broker could replace the key in `info`. Keys that matter come from somewhere else.
- A search in the local network reaches the one network that the system uses for such calls.
- IPv4 and IPv6 players do not meet directly.

## Acceptance
- Tests run with simulated routers, 30 ms, 10 ms jitter and 5 % loss: the ways of the table are found. An encrypted match of 37 s runs directly and over the broker. Three friends play a minute, 55 s of it without the broker. Rooms are listed, full and closed. Rubbish stops nothing.
- `cargo run --release -p thrust-net --example broker -- --try` lets two players meet over real sockets of one computer.
