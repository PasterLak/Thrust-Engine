# 028 Panes

## Goal
One frame shows the scene from several places: split screen, a map from above, the picture of a camera on a wall. Each view has its own size, lens and history.

## Design
`Renderer::render_panes` draws one to four `Pane`s in place of `Renderer::render`. A pane has an eye, `forward`, `up`, a `Lens`, a size in pixels and an optional corner in the output.
- Panes with a corner are copied into `Renderer::screen` in the order given, so a later one lies over an earlier one. Free places are black. The overlay lies over all of them.
- A pane without a corner is drawn but not placed. `Renderer::pane_screen` returns the picture of any pane, and `Renderer::show_pane` puts it on a material of the scene in place of its color texture. `Material::emissive` decides how bright that screen is. It shows the frame before, or the same frame when its pane comes earlier in the list, and may show itself.
- Animation, structures, sky and streaming run once. Everything from the first ray to the finished picture runs per pane, one after the other, with shared short-lived images (`specs/021-vr.md`).
- Detail that depends on the distance follows the nearest eye of all panes.

## Lens
`Lens::Orthographic { height }` sees a box `height` metres high and as wide as the size of the pane asks. Rays start side by side on the plane through the eye and run along `forward`, so nothing behind that plane is seen.
- Shaders start primary rays with `primaryOrigin` and `primaryDirection`, never from `Frame::eye`. Distances to the camera come from `seenFrom`, the width of a pixel from `pixelCone`.
- Falling rain, snow and lens flares belong to a place close to an eye and are left out. Fog counts from the plane, so a map wants its eye just above the highest thing it shows.

`Lens::Panini { vertical_fov, strength }` keeps things near the edge of a wide picture from being stretched. Upright lines stay straight, level lines bend. Worth it above about 90 degrees across.
- `strength` goes from 0, the perspective picture, to 1, where a ball stays round all along the horizon. `vertical_fov` holds for the middle column. `Lens::panini(horizontal_fov, strength, size)` starts from the angle across, which must stay below 180 degrees.
- With `x`, `y`, `z` along the axes of the camera only the divisor changes: `w = (strength * length(x, z) + z) / (strength + 1)`. `projectClip` and `projectPrevious` do this, `primaryDirection` is the exact inverse. Nothing is resampled, so the middle stays sharp.
- `Settings::panini` is the same strength for `Renderer::render`, with the field of view of `View`. It works with every upscaler but not with ray reconstruction, whose matrices cannot hold it.
- Triangles with straight edges cannot show it, so rays find every surface: no raster path, no direct light, and a card without rays returns `render.panini`. Debug lines are cut into 16 pieces. Particles and sprites turn towards the eye around the upright axis.
- `Pane::place` tells where a point of the world is in the picture, `Pane::ray` what lies under a place such as the mouse. Both work for every lens.
- The raster renderers have the same lens as `Effects::panini`, made in another way (`027-shared-raster.md`).
- `panini enlarged` compares a turning camera with DLSS, FSR, XeSS and the built-in upscaler: Panini loses no more than perspective. The vendors need `--features dlss,upscalers`.

## Limits
- At most 4 panes, each at least 128 pixels on both sides and inside the output.
- DLSS, neural rendering, HDR output, the studio and path tracing of more than one pane return `render.panes`. Motion blur and depth of field are off.
- Rays find every surface, the raster path is off. One view that fills the window is faster through `Renderer::render` in large scenes.
- The state of a pane is made at its first use. A pane that is not drawn shrinks to 128x128, and so do the histories of the simple view while panes are drawn. Changing between the two ways or the size of a pane waits for the GPU, so do it on a cut and not every frame.

## Measured
RTX 3060 Ti, example `panes`: two halves of 1280x720, a map of 240x240 and a camera picture of 480x270 take 4.6 ms of GPU time and 0.95 ms of CPU time. Putting them together takes 0.04 ms.

Example `panini -- timings`, one pane of 1280x720: 3.85 ms of GPU time in perspective, 4.00 ms with the Panini lens of the same 120 degrees. Perspective pays nothing for the lens: the filter takes 0.59 ms with and without its code.

## Acceptance
`cargo run --release -p thrust-render --example panes -- --validation` fails when
- an orthographic picture is more than 2.5 of 255 off the path tracer, or a box is more than 1.5 pixels from its place;
- a pane looks different beside others, or the simple view different afterwards;
- a frame allocates.

`cargo run --release -p thrust-render --example panini -- --validation` fails when
- strength 0 differs from perspective, or a Panini picture is more than 0.5 of 255 further off the path tracer than perspective;
- a ball near the edge is not round or not where `Pane::place` expects it;
- a turning camera leaves more behind than in perspective, a long line does not bend, or `Settings::panini` gives another picture than the pane.
