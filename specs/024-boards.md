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

## Cameras
- `Renderer::film_board` gives a board the view of a camera in place of a canvas: `Film` is an eye, two directions, a field of view and a size up to 2048 on a side. `None` stops it and the last picture stays. `paint_board` ends it too.
- `thrust-gl` only. The scene is drawn a second time into one target that all cameras share, and copied into the picture of the board. At most one camera a frame, in turn, and only for boards that are seen from the front. Four screens in view get a new picture every fourth frame each.
- The view has the materials, lamps, sky, particles and splats of the main one. It has no mirrors, no occlusion, no darker edges and no motion blur. Shadows of the sun are those of the main view, so places far from it have none.
- A camera that sees its own board shows the picture before.
- AMD Renoir, 1280x720, a nearly empty scene, time of the graphics card: 8.1 ms without, 8.7 ms with 512x288, 14.8 ms with 1280x720. Not for headsets.

## Memory
- A camera takes 4 bytes a pixel for each board and one target with depth and samples of its size.
- 32 boards, 8 million pixels together, 4 bytes each on the GPU and the same on the CPU to find what changed.
- Only the rows between the first and the last change are sent again.

## Limits
- Boards give no light and are not seen in mirrors.
- Particles and glass in front of a board do not cover it.

## Acceptance
- Tests in `boards.rs`: the rectangle on the screen, no back, only changed rows.
- `thrust-vr-lab --tour` draws the windows of nine rooms with no validation message.
- `cargo run --release -p thrust-gl --example screens`, also with `--es`: a camera on a board that fills the view gives the picture of the camera itself within 1.5 of 255, no heap allocation per frame.
