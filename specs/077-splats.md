# 077 Splats

## Goal
Places and things scanned from photographs or films, made of soft coloured spots (Gaussian splats), inside of ordinary scenes, on every card that runs `thrust-gl`.

## Interface
- `Splats::load(path)` and `Splats::read(bytes, name)` read the binary PLY files that training programs write, and `.splat` files with 32 bytes for each spot. `Splats::collect` takes `Splat`s made by a program. Spots nobody could see and those with broken numbers are left out.
- `Renderer::add_splats` sends them to the card, `place_splats` gives them a transform, an opacity and a brightness, or hides them, `remove_splats` frees them. They stay when another scene is loaded.
- Scans often have their Y axis downwards. The program turns them.

## Design
- 32 bytes for each spot in a texture: place, colour with opacity, and its shape as six numbers of 16 bits with one common size. A side thinner than about 1/180 of the longest gets that thickness.
- Only the order changes. A thread for each cloud sorts by depth in 65 536 steps, far ones first, whenever the view has turned by more than about a degree. The picture never waits, except for the first order. The steps cover the middle 98 % of the spots with a margin, so strays far away do not make them coarse. Without threads the sorting is done at once.
- One quad for each spot, drawn after glass and before boards and particles. Things in front cover them. Colours are taken as they were trained and are mixed after the tone curve, so exposure does not change them, the grading of the whole picture does.

## Limits
- 16 clouds with 4 194 304 spots together: 32 bytes each on the card, 12 for three orders, and 22 in memory for sorting.
- One colour from all sides, higher harmonics of the file are left out. No packed PLY, SPZ or glTF.
- They take no light, throw no shadows, and are not seen in mirrors, probes and by motion blur of moving things. Clouds that reach into each other are drawn one after the other.
- `thrust-gl` only. `thrust-render` and `thrust-metal` do not draw them yet.

## Cost
AMD Renoir (Ryzen laptop, no card of its own), 1280x720, 4 samples, a ball about half as high as the picture. Time of the graphics card for the whole frame, with other programs running, so only the growth counts:

| Spots | GPU | Ready in |
|---:|---:|---:|
| none | 15.8 ms | |
| 100 000 | 27.5 ms | 88 ms |
| 400 000 | 49.9 ms | 324 ms |
| 1 000 000 | 91.6 ms | 793 ms |

CPU time of a frame grows by less than 0.2 ms.

## Acceptance
- `cargo run --release -p thrust-gl --example splats`, also with `--es`: two walls behind each other show the right one from both sides with exact colours, no heap allocation per frame, the picture is the same as before once they are removed. `--file` shows a file, `--measure` gives the table.
- Tests of `thrust-asset` and `thrust-raster` for files, damaged files and the order.
