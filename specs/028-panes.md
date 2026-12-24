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

## Limits
- At most 4 panes, each at least 128 pixels on both sides and inside the output.
- DLSS, neural rendering, HDR output, the studio and path tracing of more than one pane return `render.panes`. Motion blur and depth of field are off.
- Rays find every surface, the raster path is off. One view that fills the window is faster through `Renderer::render` in large scenes.
- The state of a pane is made at its first use. A pane that is not drawn shrinks to 128x128, and so do the histories of the simple view while panes are drawn. Changing between the two ways or the size of a pane waits for the GPU, so do it on a cut and not every frame.

## Measured
RTX 3060 Ti, example `panes`: two halves of 1280x720, a map of 240x240 and a camera picture of 480x270 take 4.6 ms of GPU time and 0.95 ms of CPU time. Putting them together takes 0.04 ms.

## Acceptance
`cargo run --release -p thrust-render --example panes -- --validation` fails when
- an orthographic picture is more than 2.5 of 255 off the path tracer, or a box is more than 1.5 pixels from its place;
- a pane looks different beside others, or the simple view different afterwards;
- a frame allocates.
