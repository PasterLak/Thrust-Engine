# 044 Screen effects

## Goal
A game adds its own full-screen effects without a change to the engine.

## Interface
- `ScreenEffect` in `thrust-scene`: a name for messages, a stage and the source text. `Renderer::add_effect` compiles it and returns its number, `Renderer::set_effect` turns it on with eight numbers or off with `None`. At most 8 effects (`MOST_SCREEN_EFFECTS`). A new effect is off.
- Effects run in the order they were added. A broken source returns an error that names the effect and its line, and changes nothing.
- With an asset pack the compiled shader comes from the pack, so a release needs no compiler. An effect must have been added once with the folder store before `export`.

## Stages
| Stage | Colours | Runs |
|---|---|---|
| `EffectStage::Light` | Linear light, not limited to 1 | After upscaling and lens blur, before exposure is applied. The halo of bloom is made before it |
| `EffectStage::Picture` | Finished colours from 0 to 1. With `Settings::paper_white` they are scRGB values | After the tone curve and `show_overlay`, before boards, lines, quads and sheets |

## Source
The same words as in surface shaders (`vec3`, `mix`, `fract`, `ramp`, `fbm`). The text defines `vec3 paint(Pixel pixel)`.

- `Pixel`: `color`, `view` (direction from the eye), `place` (world), `uv`, `size` in pixels, `away` in metres, `time` in seconds.
- `picture(uv)` is the colour elsewhere, `away(uv)` the distance, `facing(uv)` the normal. `effect.values[0]` and `[1]` hold the eight numbers.

## Cost and limits
- Two images of the graph take turns, so any number of effects needs the same memory, and none without an effect. No copy is made: tone mapping writes into one of them when a picture effect follows.
- 0.02 ms for each simple effect, 0.05 ms for one with nine samples, at 1280x720 on an RTX 3060 Ti (`screen_effects` example).
- Split views (`render_panes`) run picture effects in every pane and leave out light effects, like lens blur.
- Only `thrust-render`. The raster renderers map tones while they draw and have no picture to work on.

## Acceptance
`cargo run --release -p thrust-render --example screen_effects -- --validation`: chains of one to three effects that change nothing stay within the noise between two frames, a turned picture turns back, a broken text is refused. The `panes` example does the same in four views.
