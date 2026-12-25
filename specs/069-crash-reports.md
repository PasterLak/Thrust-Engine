# 069 Crash reports

## Goal
When a game falls on the computer of a player, its author can learn why.

## Interface
`Crashes` in `thrust-platform`.
- `Crashes::watch(CrashDesc { game, version, keep })` at the start of the program. Reports go to the folder `crashes` beside the saves of `064-saves.md`, at most `keep` of them. `watch_at` takes another folder.
- `fact(name, value)` adds what the game knows, like the graphics card, the driver or the level. `trail(text)` keeps the last 64 lines, `log` adds to them as well.
- `failed(&error)` is for an error that ends `main`.
- `reports` at the next start gives them, newest first, `forget` deletes one. The game shows the text and asks before it sends it anywhere: the engine never does.

## What is caught
- Panics, with the names of functions as far as the program has them.
- On Windows also forbidden memory, a full stack and other exceptions, in drivers too. The stack is then a list like `nvoglv64.dll+0x1234`. A file with symbols of the same build turns the numbers of the own program into names.
- A thread that waited since the start writes the report, because the fallen thread may have no stack left. The program then ends without the window of the system.
- After 4 reports a run writes no more.

## Limits
- Linux, macOS and Android catch panics only. Browsers show panics in their console and keep nothing.
- A panic that the program catches leaves a report too.
- Nothing is written when the system stops the program, or when memory is so damaged that the writing thread falls as well.
- The folder of the user is replaced by `~`. Lines and facts of the game are kept as they are, so it must not put secrets there.

## Acceptance
`cargo test -p thrust-platform --test crashes` starts programs that fall in every way and reads their reports.
