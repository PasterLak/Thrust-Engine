# 066 Ropes

## Goal
Ropes, cables and chains that hang, swing, lie over things and carry loads much heavier than themselves, without stretching like rubber.

## Interface
Part of `RigidBodies` in `thrust-physics`.
- `add_rope(&RopeDesc)` returns an index. Each of the two `ends` is `Hold::Free`, `Hold::Place` or `Hold::Body(index)`. A `length` above the distance lets it sag.
- `set_rope_length` winds it up or lets it out at `reel` metres per second: a winch or a grappling hook. `move_rope_end` leads a fixed end, `hold_rope` ties or lets go.
- `cut_rope(rope, near)` cuts the nearest piece. Above `strength` newtons it tears by itself. `rope_tension` tells the load.
- `rope_points` gives the line, `rope_tube` with `RopeDesc::tube_triangles` a round mesh for the renderer.

## Solver
- A rope is a chain of points with a mass. In each of 4 small steps per step of the rigid world all pieces are solved together as a system with three diagonals, up to 4 times until it fits to 1/100 000. That takes as long as one round of the usual piece by piece method, but a thin rope then holds any weight.
- A body at an end is part of the system with its mass and inertia, and gets the pull before its own step. A rope pulls and never pushes.
- `stretch` is the share it grows per newton, 0.03 % for 100 N by default. It takes the noise of rounding out of a load at rest.
- Points and the middles of pieces touch terrain, walls and bodies with the contacts of `047-soft-bodies.md`, with the radius of the rope and friction, and push back.
- A still rope sleeps with its load. A load that swings is kept awake until it hangs still.

## Limits
- Ropes do not touch themselves or each other. Between two contact points, half a piece apart, a sharp edge can stand in the rope.
- At most 512 pieces. No twist, `stiffness` only makes bends rounder.

## Cost
24 pieces with a moving crate: 6 µs per step of 1/120 s with 100 of them, 12th Gen Intel(R) Core(TM) i7-12700K. `cargo test --release -p thrust-physics --lib rope::tests::cost -- --ignored --nocapture`.

## Acceptance
Headless tests: 200 kg on a rope of 0.2 kg hang within 2 cm and rest, a winch lifts them. A pendulum keeps its period within 3 %. A loose rope hangs as deep as a catenary within 3 cm. A rope lies over a wall, tears, is cut, never pushes and does not feel a shift of the origin.
