# 024 Boards

## Goal
Flat pictures made by the CPU (windows, signs, readings) stand in the world, are as sharp as the screen allows and cost nothing while they do not change.

## Design
- `Renderer::paint_board` gives a board its picture from a `Canvas`, `Renderer::place_board` puts it somewhere or takes it away. `Board` is a transform, a size in metres and an opacity. The front looks along `+Z`, there is no back.
- Boards are drawn after the picture is finished, at the resolution of the screen and not of the traced image. No upscaler, exposure or motion history touches them, so small text stays readable and never smears.
- Each board has its own dispatch over the rectangle it covers on the screen. A board outside the view costs nothing, and the cost of the others follows their area.
- Four samples per pixel with bilinear reading. Alpha is weighted, so rounded corners have no dark edge.
- The depth image hides what stands behind something. Its resolution is the traced one, so these edges are a little softer than the text.
- Farther boards are drawn first.

## Memory
- 32 boards, 8 million pixels together, 4 bytes each on the GPU and the same on the CPU to find what changed.
- Only the rows between the first and the last change are sent again.

## Limits
- Boards give no light and are not seen in mirrors.
- Particles and glass in front of a board do not cover it.

## Acceptance
- Tests in `boards.rs`: the rectangle on the screen, no back, only changed rows.
- `thrust-vr-lab --tour` draws the windows of nine rooms with no validation message.
