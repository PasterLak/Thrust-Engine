# 050 Video

## Goal
Clips on screens in the world and in the interface, in step with their sound, on every platform the engine runs on.

## Files
AV1 with 8 bits and 4:2:0 in an IVF file, sound as a WAV of its own. Any ffmpeg makes both:
`ffmpeg -i film.mp4 -map 0:v -pix_fmt yuv420p -c:v libsvtav1 -crf 32 -g 60 -svtav1-params fast-decode=1 film.ivf -map 0:a -ac 1 -c:a pcm_s16le film.wav`
Pictures up to 4096 on a side. A shorter `-g` makes jumps faster and the file larger.

## Interface
- `Reel::new(bytes)` checks the file and gives its size, rate and length. `Movie::new(reel, &MovieDesc)` starts a thread that keeps 4 pictures ready.
- `Movie::show(seconds)` turns to the newest ready picture of that moment and says whether it is a new one. It never waits and never shows a picture too early. `Movie::wait` waits for the exact one: for tests, recorded films and cutscenes that are scrubbed.
- `Movie::pixels` are colours for `Canvas::copy`. The canvas then goes to a board (024) or the overlay.
- The time comes from the program: the same clock starts the sound with `Space::play_from`. A `Director` (048) works as that clock.

## Rules
- A moment before the last picture, or behind a later beginning than the thread has reached, is sought from the nearest whole picture before it. Otherwise the thread catches up.
- Colours follow the matrix and range in the file, without one BT.709 from 720 rows on and BT.601 below.
- Damaged files are refused when they are opened or give an error from `show`.

## Cost
`rav1d` without its assembler parts, which would need `nasm` on every machine that builds the engine. i7-12700K, 1280x720, a picture decoded without colours:

| Threads | Moving photograph | Test pattern with much motion |
|---:|---:|---:|
| 1 | 8.9 ms | 13.7 ms |
| 2 | 5.9 ms | 7.7 ms |
| 4 | 3.2 ms | 4.0 ms |

Copying a picture into a board takes at most 2.4 ms of the frame that shows a new one. Four pictures of 1280x720 take 15 MB, and the canvas and the board as much again for each copy. The decoder takes memory for each packet on its own thread.

## Limits
- Sound follows the clock of the device and the picture that of the program. Over many minutes they may drift apart. Start the sound again at a cut.
- Boards give no light and are not seen in mirrors.
- No decoding on the graphics card yet. Without the assembler parts 3840x2160 is too slow for most processors.
- Tried on Windows only.

## Acceptance
- Tests of `thrust-video` with a clip that shows its own frame number: the right picture for each moment, jumps both ways, loops without a gap, never too early.
- `cargo run --release -p thrust-render --example video -- --check --validation`, `--clip=` and `--sound=` play files.
