# 084 Virtual shadow maps

## Goal
The sun shadows of direct light (`033-direct-light.md`, `Shadows::Mapped`) are as sharp as the pixel that shows them, from the feet of the eye to the horizon. Memory is fixed, and what does not change is not drawn again.

## Design

### Pages
- Eight levels lie around the eye, each a square of 64 by 64 pages across the light. A page has 120 texels and a border of 4 on each side. The finest texel is 1/120 m, every level doubles it, so the last one reaches 4 km around the eye.
- Of these 32768 pages, 768 can be in memory at once, in one depth image of 4096 by 3072.
- A page belongs to a place in the world, not to the eye. Moving or turning the camera, or shifting the origin (`031-large-worlds.md`), keeps every page that is still in reach.

### Frame
1. `sun_mark` looks at every fourth pixel in both directions, another one each frame, and marks the page whose texel is nearest to the size of the pixel. Air marks three levels coarser. It reads the depth of what is already drawn, elsewhere the depth of the frame before.
2. `sun_pages` runs five steps. `Keep` drops pages that left their level and collects the marked ones without memory. `Rest` lists free pages and those nobody marked. `Give` hands them out, free ones first. `Move` compares the pose of every instance with the pose it was drawn in, and marks the pages under both as stale. `Choose` picks the pages to draw.
3. `sun_casters` offers the instances over chosen pages, then sorts their clusters into one item for each page they touch. Smaller than a texel is left out, in the two far levels smaller than three.
4. One draw clears the chosen pages, two draw the opaque and the tested clusters. Clip distances keep each cluster inside its page.

A page without a finished picture is never read. The surface takes the next coarser level that has one.

### Limits on the work
- A movement below half a texel of a level leaves its pages alone. Meshes that bend in the wind or by hand count as moving all the time.
- Stale pages are drawn at most 120 times a second in the three near levels, then 60, 30 and 10 times. Far levels take turns, so that they never share a frame. A frame of more than 20 ms draws all that are due.
- When more than 128 pages wait, they are spread over several frames. New pages never wait.
- When more than 90 % of the pages are wanted, all levels become coarser step by step until it fits, and finer again below 70 %.
- A turn of the light by less than 0.0008 (0.05 degrees) keeps all pages. A larger one draws them again.
- Lists hold 262144 candidates and 262144 clusters of each kind. A page that lost a cluster stays stale and is drawn again.

### Memory
The pages take 48 MB, their lists 6.3 MB and 36 bytes for each instance. The map of roofs for rain and snow, a separate one of 1024 by 1024 that looks straight down, takes 6 MB with its lists. All of it is allocated when direct light is first used.

## Measurements
`compare` at 1600 x 900 on an RTX 3060 Ti, against the three cascades of 2048 texels used before. Each pair ran in turns, alone on the card. The clock of the card changed between pairs, so only the numbers of one row compare.

| Scene | Cascades, GPU | Pages, GPU |
|---|---|---|
| 5000 resting bodies, camera flies high | 2.85 ms | 2.89 ms |
| 5000 resting bodies, camera flies at 3.6 m | 1.07 ms | 1.17 ms |
| 5000 moving bodies, high | 1.17 ms | 1.26 ms |
| 5000 moving bodies, at 3.6 m | 2.94 ms | 3.37 ms |
| 20000 moving bodies, at 3.6 m | 3.09 ms | 3.71 ms |

So the pages cost 1 to 20 % more GPU time than the cascades and give the sharper picture: 8 mm a texel at the feet of the eye, where the first cascade had about 37 mm with its usual range. Counted on the card over 120 frames:

| Scene | Pages wanted | Pages drawn a frame, median and most |
|---|---|---|
| Resting bodies and camera | 328 to 483 | 0, 0 |
| Resting bodies, camera flies at 3.6 m | 471 | 18, 32 |
| 5000 moving bodies, at 3.6 m | 474 | 133, 215 |
| 20000 moving bodies, high | 326 | 85, 167 |

## Limits
- Only the sun or the moon. Lamps of direct light have no shadows.
- The edge is as soft as three texels. It does not widen with the distance of the caster.
- Where many wide clusters cross many fine pages, each crossing is drawn.

## Acceptance
- A scene in which nothing moves draws no page.
- A page keeps its place when the eye moves and when the origin shifts (unit tests in `sun_pages.rs`, example `moving_origin`).
- No validation messages with resting and with moving bodies.
