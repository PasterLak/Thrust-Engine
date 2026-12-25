# 035 Navigation

## Goal
Characters moved by the computer find their way through a scene, go around walls, each other and moving things, and arrive in groups. Crate `thrust-navigation`, layer L2. It uses `thrust-core` and `thrust-spatial` only, so servers and tests build it without physics, renderer or audio.

A crate of its own, because `thrust-spatial` knows no walkers, and games with their own movement need no physics engine for it.

## Ground
- `Shape` is the walker: radius, height, step and slope, and the size of a cell (0.15 m) and of a tile (64 cells).
- `Scenery` holds collision triangles and boxes, sorted by tile. `add` takes a triangle mesh with an area, `add_box` fills a turned box with an area, `BLOCKED` closes it. `add_jump` links two places: jumps, ladders, lifts. `remove` takes any of them away. Every change marks the tiles it touches.
- `Mesh::build` makes all marked tiles on several threads, `Mesh::refresh` at most a given number on the calling thread, for a door that closes while the game runs.
- A tile: triangles become solid spans per cell, spans with room above them become ground, ground nearer to a wall or a drop than the radius is taken away, the rest is merged into rectangles of one area whose four corner heights follow the ground within half a step.
- The distance to a wall is measured along the two axes, exact to one cell. Doorways get straight sides, so two walkers in front of a door can always slide back. Gaps between corners of two things need up to 1.4 times the radius. A passage is sure to be open when it is wider than twice the radius and two cells.
- The inside of a closed mesh is not ground. A mesh is closed when each edge has a neighbour, points at the same place count as one.
- Rectangles, not triangulated outlines: a third of the code, no case that fails, 16 bytes each, and all queries are clamps and comparisons. Walls at an angle cost more rectangles.
- Triangles count as ground only on their front side.
- Several walker sizes need one mesh each.

## Questions
- `Spot` is a place on the mesh. `Mesh::nearest` finds it, `trace` walks straight until a wall, `slide` goes on along the wall. `Spot`s of a rebuilt tile are rejected and have to be found again.
- `Search` is A* over rectangles with a fixed number of nodes. `begin`, then `step` with a budget over as many frames as needed, then `finish` pulls the way tight into a `Path`. Without a way it leads to the nearest place that can be reached, `complete` tells which. `path` does all of it at once. A search starts again by itself when the mesh changes.
- `Costs` has a factor for each of 16 areas. An area without a factor is closed for this walker.
- `Field` is one search from the goal to everywhere. Hordes with one goal share it.

## Movement
- `Crowd` has a fixed number of walkers. Each step the game tells the real place and velocity with `put`, calls `step` and moves its body by `wish`. `glide` moves walkers along the mesh without physics.
- `go` walks to a place, `gather` gives each walker of a group its own place around the goal, the first ones go deepest, `flow` follows a `Field`, `stop` stands still.
- Three steps make a wish:
  1. Reciprocal velocities (ORCA) against the ten nearest. In one group only those in front count, so a queue does not block its first one.
  2. Contacts: speeds of walkers that touch are corrected together until nobody presses into another. Who is in front keeps most of its speed, who is behind gives way, walls count too. ORCA alone jammed in front of a door for one person.
  3. The change is eased and limited, so bodies do not shake.
- Who is stuck behind a stuck first one steps back. Who is blocked by strangers or standing walkers turns more and more to one side.
- Standing walkers are not pushed. In a group, someone blocked by one that has arrived trades goals with it. Who has the same goal as others arrives next to them, in a circle that grows with their number.
- Who made no progress for 2 s counts as arrived within one body width of its place, and trades goals over a gap of 0.5 m instead of 0.25 m. After three waits of 4 s without progress it stays where it is, if a settled one of its group stands next to it. Before, one walker could stand wedged between settled ones for ever: 10 of 46 crowds of 110 to 200 walkers behind a door never finished, now none of 91 (Linux, 2026-12-25).
- `Obstacle` is anything else that moves.
- Searches of all walkers share one budget per step, in the order they were asked.
- `State::Jumping` tells the game to do the jump, `land` ends it.
- `Input::toward` in `thrust-character` turns a wish into stick input.

## Behaviour
Plain functions and small states, no framework: `Patrol`, `follow`, `flee`, `Hunt` (last seen place, then places around it), `Gaze` with range, angle and a callback for walls. Goals of all of them go to `Crowd::go`.

## Large worlds
The mesh and the scenery keep whole numbers of cells from where they were made. `shift` changes one offset. `Path`, `Field`, `Search` and `Crowd` shift the places they keep.

## Limits
- One level of rectangles, no coarse graph above it: a way through more rectangles than the search has nodes ends early. A goal on a small island is noticed and given up after 256 vain rectangles.
- In the crush before a door walkers of 0.6 m overlap by up to 0.15 m and their wish turns by 1.9 rad/s on average. Less easing (`EASE`) lowers the overlap to 0.03 m and doubles the turning.
- Two dense streams against each other through a door for one person can block it.

## Acceptance
- Tests of the crate: mazes against exact shortest ways, doors, slopes, stairs, floors above each other, areas, jumps, 200 walkers through a door of 1 m, equal results twice, no allocation in a steady step, shifts.
- `cargo run --release -p thrust-navigation --example measure` prints times and memory.
- `cargo run --release -p thrust-character --example navigation` draws mesh, ways and walkers into `.cache/navigation`.

Measured 2026-12-25 on an i7-12700K, one run, one thread except for the whole build:

| What | Result |
|---|---|
| Town of 200 x 200 m, 99 800 triangles, 484 tiles | 34 ms on many threads, mesh 260 KB, scenery 3.4 MB |
| One tile of 9.6 m again | 0.55 ms, 99 % 0.86 ms |
| Way of 15 m through the town | 12 us, 86 per ms |
| Way of 94 m through the town, a seventh of the goals out of reach | 199 us, 5 per ms, 99 % 0.8 ms |
| Way of 42 m through a maze | 61 us, 16 per ms |
| `nearest`, `trace` | 0.2 us each |
| `Field` over the whole town | 1.1 ms, 3.7 MB for 16 384 nodes |
| `Crowd::step`, 100, 1000 and 4000 walkers with searches | 0.05, 0.97 and 4.4 ms, 99 % 0.22, 1.24 and 5.8 ms |
| Memory of a crowd of 1000 with 8192 nodes | 2.1 MB |
| Length of ways in mazes against the shortest | 0.5 % longer on average, 0.9 % at worst |
| 200 walkers through a door of 1 m | all gathered behind it after 147 s, with a shared field 190 s |
