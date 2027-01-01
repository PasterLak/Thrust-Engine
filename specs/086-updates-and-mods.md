# 086 Updates and mods

## Goal
Players download only what changed, and nobody but the maker of a game can change it that way. Code of strangers runs in a game without reaching anything else.

## Updates
The feature `updates` of `thrust-asset` turns one pack into the next.
- `make_update(old, new, update, key)` writes a file with the entries of the new pack that differ. Entries are compared as they are packed, whole: one changed texel sends the texture again.
- `apply_update(old, update, target, proof)` builds the new pack beside the target and renames it at the end, so a stop in the middle leaves the old one. `target` may be `old`. Entries are copied in pieces of 64 kB, and nothing is unpacked.
- The result has the same bytes as the pack the maker exported.

## Trust
- An update is signed with Ed25519. `UpdateKey` is the secret of the maker and never leaves their computer, `UpdateProof` is public and built into the game.
- The signature covers the BLAKE2b hashes of the old and the new pack and the table. The table is used only after the signature holds, and the target is renamed only after its hash is right, so foreign, harmed and mixed up files change nothing.
- An update fits one old pack only, so an old update cannot bring a game back to an earlier state.
- Downloading is up to the game or its shop, the engine opens no connection for it. Programs themselves are not updated, only packs.

`cargo run --release -p thrust-asset --features updates --example update -- key my.key` makes a key and prints the proof, `make old.pack new.pack update.bin my.key` an update, `apply` tries it.

## Mods
`thrust-mods` runs WebAssembly in an interpreter. `Mod::load(code, limits)`, then `call(function, input)` gives bytes to a function of the mod and returns its bytes. What they mean is up to the game: a picture of the state in, wishes out, which the game checks like input from the network.
- A mod gets no function from outside. One that asks for any is refused, so there is no way to files, network, clock or random numbers, and the same calls give the same answers, apart from the hidden bits of numbers that are not finite.
- `ModLimits` bounds the code (4 MB), the memory (16 MB) and the work of each call (1 million units, about one for a simple instruction). Loading has the same work limit.
- A mod that fails, runs out of work or names a place outside its memory is stopped. Later calls say so until it is loaded again. Its memory counts as spoilt then.
- It keeps its memory between calls. This is not part of a saved world: a mod that must survive a save gives its state to the game as bytes.
- It exports `memory`, `room(length) -> place`, where the game writes the input, and functions `(place, length) -> place << 32 | length`. In Rust that is a `cdylib` for `wasm32-unknown-unknown` without any crate of the engine. `cargo run --release -p thrust-mods --example try_mod -- mod.wasm function text` calls it.

i7-12700K, release build, `bench_mods`, 2027-01-01, with a limit of 2 million units:

| Work | Time |
|---|---:|
| Call with 3 bytes | 0.2 us |
| Call that changes 10 000 bytes | 37 us |
| Endless loop until it is stopped | 1.5 ms |
| Endless filling of 16 MB until it is stopped | 6.6 ms |
| Loading 586 kB with 100 000 functions | 25 ms |

## Limits
- The interpreter is made for decisions, not for heavy work: a byte of the second row costs about ten instructions.
- The work limit is a number of units, not a time. On slow devices a hostile mod costs more, so lower it there or call mods from a job.
- Mods for content alone need no code: a second `AssetStore` holds their pack.

## Acceptance
- `cargo test -p thrust-asset update`: an update of a pack with one changed, one new and one removed entry holds only the two, and gives the same bytes. Foreign keys, other packs and altered files are refused and leave no file.
- `cargo test -p thrust-mods`: mods that ask for files, never end, call themselves without end, want too much memory, lie about places or are altered at random end as an error.
