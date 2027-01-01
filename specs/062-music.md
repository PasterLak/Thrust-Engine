# 062 Music

## Goal
Compressed music that starts at once, repeats without a seam, changes on the beat and steps back when somebody speaks. The audio thread never decodes, waits or allocates.

## Interface
Behind the feature `music` of `thrust-audio`.
- `Track::open(bytes)` takes a whole Ogg Vorbis, MP3, FLAC or WAV file. It stays compressed in memory. `Clip::decode` unpacks such a file at once into a mono `Clip` for sounds in space. `Track::reader` gives a `TrackReader`, which unpacks the file piece by piece with `read` and jumps with `seek`, for programs that mix themselves.
- `Music::new()` returns `Music` for the game and `Band`, a `Source`. `Mixer::under(band)` plays it below the sounds of `037-spatial-audio.md`, `Output::start(band)` alone.
- `play(&song, change)` crosses from the present song in `Change::fade` seconds. With `at_bar` the new song begins on the next bar of the present one, `Song::bar` seconds long, at full level.
- `Song::layered` plays up to 8 tracks of one sample rate in step. `set_layer(index, level, seconds)` brings drums or strings in and out as the game gets tense.
- `set_volume`, `pause`, `stop`, `duck(level)`. `Music::update` runs once per frame.

```rust
space.groups[VOICES] = settings.voices;
music.duck(if space.loudest(VOICES) > 0.05 { 0.35 } else { 1.0 });
```
- `Sound::group` puts a sound into one of 8 groups. `Space::groups` is the level of each, `Space::loudest` tells how loud the loudest sound of a group arrives, before that level.

## How it works
- A thread decodes half a second ahead into 24 parts of 1024 frames, which go round between it and the audio thread. A change of level, layer or song acts at once, because it is made while mixing and not in the parts.
- A repeat jumps to a frame, not to a packet. The decoder starts 16 384 frames earlier and drops what is before the goal, so its memory is right again. `with_loop(start, end)` sets the points, `LOOPSTART` with `LOOPLENGTH` or `LOOPEND` in a file does the same. Without them the whole file repeats, without the silence that MP3 adds.
- Other sample rates are fitted with a cubic curve.
- Two songs cross with equal power. Ducking takes 0.08 s down and 0.4 s up.
- Browsers have no thread for it: `Music::update` decodes there, at most three parts per frame.

## Cost
`cargo run --release -p thrust-audio --features music --example music`, 12th Gen Intel(R) Core(TM) i7-12700K, ms per second of sound:

| Work | ms |
|---|---|
| Decode one channel of Vorbis, MP3, FLAC | 1.1, 0.5, 0.7 |
| Audio thread with 1, 4, 8 layers | 1.1, 1.1, 3.0 |

A stereo song of 1 to 4 layers so takes about 0.3 to 1 % of a core. Memory is the file and 0.2 MB per layer.

## Limits
- No Opus, AAC or tracker files. A file is held in memory as a whole.
- The decoders add about 240 kB to the download of a browser game. A tone was decoded there in Chrome and Firefox, a whole song was not heard yet.
- `bar` is a fixed length. Songs that change their tempo need several `Song`s.
- When a frame takes longer than half a second in a browser, music has a gap. `gaps` counts them.

## Acceptance
- `cargo test -p thrust-audio --features music`: 5 s of a repeated tone stay within the error of the codec for Vorbis, MP3 and FLAC, a change on a bar is exact to 20 frames, the audio thread neither allocates nor frees.
- `cargo run --release -p thrust-audio --features music --example music -- song.ogg` plays a file.
