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
- On Linux with glibc, on x86-64 and ARM64, the signals for forbidden memory, a full stack, unknown instructions, division by zero and `abort`, in drivers and other libraries too. The signal then ends the program as it would have, so the system can still write its own dump.
- A lost graphics card on Vulkan is an error, `gpu.device_lost`, that the game gives to `failed`. Its text names the last finished pass of the oldest unfinished frame and the one after it, read from the times that are measured in every frame anyway.
- A thread that waited since the start writes the report, because the fallen thread may have no stack left. The program then ends without the window of the system.
- After 4 reports a run writes no more.

## Limits
- macOS, Android and Linux without glibc catch panics only. On Linux a full stack gives only the place where it filled, and a thread of a foreign library with a full stack leaves no report.
- The pass of a lost card was never read after a real loss: losing one on purpose hangs the driver. The reading itself is tested with real frames. A driver that gives no times after a loss makes the text say that no pass is known to be finished.
- Browsers show panics in their console and keep nothing.
- A panic that the program catches leaves a report too.
- Nothing is written when the system stops the program, or when memory is so damaged that the writing thread falls as well.
- The folder of the user is replaced by `~`. Lines and facts of the game are kept as they are, so it must not put secrets there.

## Acceptance
`cargo test -p thrust-platform --test crashes` starts programs that fall in every way and reads their reports.
