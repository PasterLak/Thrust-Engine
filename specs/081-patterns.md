# 081 Patterns

## Goal
New maps that look like a drawn one: rooms, caves, roads, platforms. `thrust-patterns` learns from a small sample which cells may meet and fills a map of any size with them, known as wave function collapse. The crate is optional and depends on `thrust-core` alone.

## Use
- `Pattern::learn(samples, options, limits)` looks at every square of `side` 2 or 3 cells. Two keeps neighbours right, three also keeps shapes such as the width of a corridor.
- `edges` learns what stands at the border, so a sample with a wall around gives maps with a wall around. `mirrored` and `turned` add the same squares seen from other sides.
- `grow(width, height, seed, fixed)` gives the cells. `fixed` holds cells that are already decided, such as a door or a start. The same seed gives the same map everywhere.

## Design
The cell with the fewest possibilities left is decided first, by chance and as often as in the sample. What this rules out for its neighbours spreads through sets of bits. When a cell has nothing left, the last decision is taken back and forbidden. If that does not help, a square around the place is opened again and filled anew, and its size grows by chance when the same region fails again. So a mistake stays local and large maps cost little more per cell than small ones.

## Limits
`patterns.none` when no map was found, `patterns.limit` for more than 1024 different squares, 262 144 cells or too much work. A map follows the sample in every small place, but nothing promises that all rooms can be reached: check that with a search and take the next seed. With `side` 3 and a hard sample a third of the maps of 128 x 128 reached the limit of work: grow such maps in pieces with `fixed` cells, or take `side` 2.

## Cost
`cargo run --release -p thrust-patterns --example patterns_cost` on a Core i7-12700K: with 2 cells at once a map of 64 x 64 takes 6 ms and 256 x 256 takes 0.2 s. With 3 cells and a sample of rooms, 32 x 32 takes 7 ms and 64 x 64 takes 70 ms, 230 ms at worst. That is work for loading a level or for another thread, not for a frame.

## Acceptance
`cargo test -p thrust-patterns`: every square of 40 new maps occurs in the sample, fixed cells stay, impossible ones are refused, equal seeds give equal maps, samples that need repairs are solved.
