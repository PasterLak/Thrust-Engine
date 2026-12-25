# 059 Sealed links

## Goal
Nobody on the way can read, change, repeat or invent packets of a match. Host, guest and peers need no change.

## Interface
`Sealed::new(link, trust)` wraps any `Link` and is one itself: `Host::new(Sealed::new(UdpLink::bind(address)?, trust), desc)`.

| `Trust` | Who proves what | Where the key comes from |
|---|---|---|
| `Host { private }` | The server is the real one, players stay unknown to the seal | `HostKeys::random` once, `private` stays on the server |
| `Guest { host }` | The same, from the player's side | `HostKeys::public`, built into the game or sent by its lobby |
| `Circle { secret }` | Everyone who has the secret belongs to the match | `Trust::random_secret` per match, handed out over a protected way |

A secret has to be 32 random bytes. A word that players type is guessed quickly.

## How it works
- The handshake is the Noise protocol, `NK` for a server and `NNpsk0` for a circle, with X25519, ChaCha20-Poly1305 and BLAKE2s from the crate `snow` (D111). Every session has fresh keys, so a stolen key opens no recorded match.
- One packet each way, repeated until it is answered. Packets sent before that are dropped, as if lost: everything above repeats what matters.
- Every packet carries the number of its session and its own number. A window of 64 packets drops repeated ones.
- After 3 s of silence a new session is asked for beside the old one, so a program that starts again is heard again.
- A packet grows by 29 bytes, to 1229 at most: with its headers it fits into the 1280 bytes that every IPv6 way carries.

## Limits against floods
- An answer is smaller than the question, so nobody can use a server to flood someone else.
- 200 new sessions a second and 256 in all, four per address. A session that proves nothing within 3 s is dropped. A flood can keep new players out, but not those who play.
- Sizes and times of packets stay visible. A player's own program still sees everything it is sent.
- Not in a browser: its links bring their own encryption.

## Measured
i7-12700K, example `duel`, two runs each: a whole update with one packet out and about one in takes 16 us sealed and 9 us open. 2000 strangers cost 0.16 s together with their own work, and 450 were answered at most. Nothing is allocated per packet.

## Acceptance
- Tests: a match goes on while a quarter of the packets are repeated or changed ones. A false server gets no player, another secret no match. Written words are not found in any packet. A program that starts again is heard again. A flood is bounded.
- `cargo run --release -p thrust-net --example duel` is sealed, `--open` is not.
