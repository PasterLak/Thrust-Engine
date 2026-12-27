# 064 Saves

## Goal
A player never loses a game: not to a power cut in the middle of writing, not to a damaged file and not to a new version.

## Interface
`Saves` in `thrust-platform`.
- `Saves::open("Studio Game")` uses the folder of the system: `%APPDATA%` on Windows, `~/Library/Application Support` on Macs, `$XDG_DATA_HOME` or `~/.local/share` on Linux, the folder of the app on Android, the storage of the page in browsers. `Saves::at(folder)` is for tools and tests.
- `write(slot, &save)` and `read(slot)`. A `Save` has a `version`, a body and an `info` of up to 1 MB, for example place, hours played and a small picture. What the bytes mean is up to the game, `World::save` of `thrust-ecs` gives a body that still loads after fields were added or removed (`005-ecs-and-jobs.md`, Snapshots).
- `list` reads only the infos, newest first, for a menu.
- `write_later` writes on a thread, because waiting for the disk can take longer than a frame. `written` tells how it ended. Dropping `Saves` waits for it. Browsers write at once.
- `read_as(slot, version, &upgrades)` brings an old body up step by step. The last step makes `version`. A save of a newer game is refused.

## How it works
- A save is written to a draft, forced to the disk and then given its name, so a cut leaves the old one. The save before is kept as a backup, but only when it is whole.
- Two sums guard head with info and body. When one is wrong, the backup is read and `from_backup` says so.
- Slots are named with a to z, 0 to 9, - and _, so that they work everywhere.

## Limits
- The sums find damage, not cheating. Nothing is encrypted or compressed.
- Browsers keep about 5 MB per page and clear it when the user does.

## Acceptance
Tests change every byte of a save and cut it at several lengths, and always read the one before. `bash tools/web.sh browser --try chrome` keeps a save in a browser.
