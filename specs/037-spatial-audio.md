# 037 Spatial audio

Status: built and tested in `thrust-audio`, headless.

## Goal
Sound that has a place: around the head for headphones and VR, dull behind walls, heard from open doors, with the echo of the room. Cheap enough for hundreds of sounds, without a click, a lock or an allocation in the audio thread.

## Two halves
`Space::new(Limits)` returns two values.
- `Space` stays with the game. It keeps sounds, listener, openings and rays. `Space::update(seconds, walls)` runs once per frame, after sounds and listener were moved.
- `Mixer` is a `Source` for `Output::start`, or is filled by hand in tests and servers. `Mixer::under` adds a flat stereo source such as music or a game's older mixer.
- Three packets go round between them in bounded channels. A packet carries everything of one frame, so listener and sources always move together. When the audio thread holds all packets, the game keeps its draft: nothing is lost and nobody waits.
- Ended clips and streams travel back in a packet and are freed by the game.

## Sounds
- `play` takes an `Arc<Clip>`, `play_from` starts it in its middle, `stream` a `Stream` that makes mono samples. Both return a `SoundId`, or nothing when `Limits::sounds` are in use. `sound_mut` moves or changes a sound, `stop` fades it within 3 ms.
- `Sound`: `loudness` is the level at `near` metres and within. It halves with each doubling of the distance and is silent at `reach`. `size` softens the edge of walls and keeps rays from hitting the source's own body.
- Identity turn looks along -Z, +X is right, +Y is up.
- A sound starts after its first rays, so the first sample is already dull behind a wall. When a frame starts more sounds than the ray budget allows, the rest start in the next frames.

## Head
A formula instead of measured filters: no data, no licence, a few operations per sample.
- Delay of each ear by the path around a sphere of 8.75 cm (Woodworth). Read from a short line with cubic interpolation.
- Shadow of the head by one pole and one zero (Brown and Duda 1998): the near ear gains up to 6 dB of high tones, the far one loses up to 20 dB, low tones stay equal.
- Height by a notch that rises from 5.3 kHz below to 12 kHz above, behind by 5 dB less above 4 kHz.
- Direction is a vector that glides towards its goal (8 ms) and is never normalized. A turn by 180 degrees or a way through the head passes the middle, without a jump.

## Walls
- The game gives a `Walls`: a closure or type that answers a ray with distance and `Material`, for example from its physics. `Boxes` is a ready one over `thrust-spatial`. `()` has no walls.
- One ray looks from the listener to a changing point of the source, a second one back from the source when the first is blocked. So up to two walls count. `Material::pass` is the level that comes through, `cutoff` the frequency above which it is lost. Results glide over about five looks.
- `Limits::rays` (48) is the budget per frame for sounds, which take turns. The room takes 8 more. A jump of the listener by more than 2 m looks at everything at once.
- `Opening` is a door or window with a place and `open` from 0 to 1. The shortest way through any number of open ones is found, a blocked sound is then heard from the first opening on that way, with the length of the whole way, quieter and duller with each bend. At most 32 openings, further ones are ignored.

## Rooms
- 64 directions around the listener measure distance and absorption. Volume and mean absorption give the decay for low and high tones (Eyring) and the level. A missing wall absorbs everything. With more than 42 % open directions there is no echo.
- `set_room` replaces the measurement, `Room::shoebox` computes one.
- One echo for all: four all-pass filters, then eight delay lines with a Householder matrix. Each line loses just as much as its length needs for the wanted decay. Changes glide over 0.25 s. Every sound has its own send, which hardly depends on distance inside the room. The level is 6 dB below the diffuse field theory, because first reflections come separately.
- First reflections are six taps of the same send, from the nearest wall in each axis direction, with delay and side. They are right for sounds near the listener, such as own steps.

## Distance
- Air takes high tones: the cutoff falls with the square root of the way, 4.4 kHz at 100 m, 1.4 kHz at 1 km.
- Doppler shift comes from the change of the distance. Changes faster than 300 m/s count as a jump and are not bent.
- `travels` delays the start by distance over 343 m/s. The Doppler shift then keeps the delay right while the sound plays, without a delay line.

## Voices
`Limits::voices` sounds are computed, the loudest first, one with a voice counts 1.3 times. The others fade within one block, move on silently and return at their place in the clip. A stream stands still meanwhile.

## Origin
The mixer only knows directions and distances from the listener. `Space::shift` and `Boxes::shift` move the rest, so a `Shift` of `031-large-worlds.md` cannot be heard.

## Cost
Blocks of 128 samples. Four voices are filtered together in one vector. `cargo run --release -p thrust-audio --example measure`, 12th Gen Intel(R) Core(TM) i7-12700K, 48 kHz, clips of 44.1 kHz, 64 boxes, 8 doors:

| Voices | Audio thread, ms per second of sound, still | Moving head and sources | Game, µs per frame | RAM |
|---|---|---|---|---|
| 0 | 1.2 | 1.5 | 2 | 0.14 MB |
| 32 | 16 | 14 | 7 | 0.24 MB |
| 128 | 47 | 51 | 16 | 0.57 MB |
| 256 | 92 | 101 | 26 | 1.0 MB |

About 0.4 ms per voice and second, so 48 voices take 2 % of one core.

## Limits
- One listener. The echo is that of the listener's room, not of the source's.
- Head and ears are average ones. Distance below one metre changes only the level.
- An `Output` that loses its device drops it, and reopens on the default device after at most a second with the same `Source`; it tries again each second while there is none. `Output::is_lost` tells the state. A thread that sleeps otherwise does this, so the callback takes no lock and allocates nothing. While lost, the source stands still.
- An output whose rate is not 48 kHz keeps the right decay and pitch, only the echo's colour changes.

## Acceptance
- Delay between the ears within 0.075 ms of the theory of a sphere for six directions, 12 to 24 dB between the ears at 6 kHz, below 1.5 dB at 150 Hz.
- A brick wall takes 23 dB at 80 Hz and at least 15 dB more at 2 kHz than at 500 Hz. A hidden sound is louder on the side of the open door.
- Measured decay within 8 % of the wanted one from 0.3 to 5 s. Rays find the decay of three rooms within 0.7 to 1.4 of the formula.
- Fast heads, sources, teleports, stolen voices and changing rooms stay below a fixed second difference between samples.
- A path with shifts of the origin differs from the one without by less than 0.0002.
- No allocation and no release on either side in 290 frames with starts and ends (`tests/steady.rs`).
- `cargo run --release -p thrust-audio --example walk` writes a walk through a house to `.cache/walk.wav`, for headphones.
