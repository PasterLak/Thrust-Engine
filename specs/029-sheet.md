# 029 Sheet

## Goal
Flat drawing over the finished picture on the GPU: sprites, simple shapes and text for interfaces and 2D games. Ten thousand marks fit into a fraction of a millisecond, and text is sharp at any size.

## Design
`Renderer::sheet` returns the `Sheet` of the next frame. A program fills it before `render` or `render_panes`, and it is empty again afterwards. Marks lie over the picture, the panes and the overlay in the order of the calls. Positions are pixels of the output, from the top left corner.
- `shape` draws a box with round corners, a border and a turn. `rect`, `circle` and `line` are short forms of it.
- `sprite` draws a part of a picture with tint, turn and round corners. `crisp` keeps the pixels of small pictures square with soft edges, at any size and turn. Without it the picture is filtered and uses its smaller versions.
- `text` writes from the left end of the baseline. `\n` starts a new line. `Style` holds font, size in pixels per em, color and outline. `width` measures the longest line.
- `paragraph` writes text from the top left corner of a column and starts a new line where a word would leave it. `Align` puts lines at the start, middle or end; the start of Arabic and Hebrew is the right side. It returns the size it took, and `measure` gives the same size without drawing.
- `look` sets a transform for the marks after it, a camera for 2D games. It moves, turns and scales evenly.
- `label` writes one line into a width, on the side that `Align` names. A longer line ends with an ellipsis, on the left in Arabic and Hebrew. Nothing is drawn where not even the ellipsis fits.
- A box thinner than a pixel is as weak as it is thin, so an empty bar leaves no line. A clear box or letter does not tint its border.
- `clip` cuts the marks after it to a box of output pixels.
- `Renderer::load_picture` takes RGBA pixels and makes the smaller versions, `drop_picture` gives them back. Both are for loading, not for every frame.

One vertex shader turns each mark of 64 bytes into a quad, without vertex or index buffers, one fragment shader covers all kinds. Marks need no sorting by picture. Colors are blended as they are written in the picture, so tints look like in a paint program. HDR output lifts them to paper white.

## Letters
The curves of a letter are read from the font at its first use and sent to the GPU once. The fragment shader adds up the exact area that the outline covers in each pixel, so there is no atlas, no size to choose and no blur. Curves are split finer the larger they are drawn. An outline around text uses the distance to the same curves.
- Scripts that join, stack or turn around their letters are set by `thrust-text` (`specs/052-scripts.md`). A letter that the chosen font lacks is taken from another font of the sheet.

## Limits
- 65 536 marks in a frame, more are ignored. The two buffers grow in powers of two up to 4 MB each.
- 1 MB of curves, about 2500 letters. A full store is emptied for the next frame, and letters without a place are left out of one frame, but keep their width.
- In a headset nothing is drawn. Signs in a headset are boards (`specs/024-boards.md`).
- 4096 pairs of letters with their distance are kept, because fonts are slow to search. A full store is emptied.
- An unused sheet makes no pass, no buffer and no pipeline.

## Measured
RTX 3060 Ti, 1280x720, example `sheet`: 10 000 turning sprites take 0.13 ms of GPU time, a page of 10 000 letters of 14 pixels 0.46 ms. Handing either over costs under 0.06 ms of CPU time in `render`, without the calls that fill the sheet.
Ryzen 7 PRO 5850U: measuring a known paragraph of 260 letters with line breaks takes about 32 us in Latin and 17 us in Arabic, without an allocation (`cargo test --release -p thrust-render --test sheet_cost -- --ignored --nocapture`).

## Acceptance
`cargo run --release -p thrust-render --example sheet -- --validation` fails when
- an empty sheet adds a pass, or a frame allocates;
- text of 14 pixels is more than 2 % off the same letters drawn by `fontdue` at that size, or 1 % at 40, 110 and 400 pixels;
- Arabic and Hindi are more than 5 % off a canvas, which puts letters on whole pixels;
- a bar of 0, 0.25 or 1 pixel is not as strong as it is wide, or the color of a clear box shows in its border;
- a paragraph leaves its column, differs from its measured size or allocates per frame;
- an outline has a wrong width, a later mark lies under an earlier one, or a clip misses its edge.
`--simple` uses direct light, for slow cards. The unit tests in `sheet_pictures.rs` check thin bars, clear boxes, and paragraphs on any Vulkan 1.3 driver, and are skipped without a shader compiler.
The example also measures 10 000 turning sprites and a page of 10 000 letters.
