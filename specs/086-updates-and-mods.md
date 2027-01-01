# 086 Updates and mods

## Goal
Players download only what changed, and nobody but the maker of a game can change it that way.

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

## Planned
- Mods in a sandbox without files and network, with a limit of time and memory.

## Acceptance
- `cargo test -p thrust-asset update`: an update of a pack with one changed, one new and one removed entry holds only the two, and gives the same bytes. Foreign keys, other packs and altered files are refused and leave no file.
