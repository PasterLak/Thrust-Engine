# 047 Soft bodies

## Goal
Things that squash and spring back, and metal that keeps its dents, next to rigid bodies and at a cost a game can pay.

## Interface
- `RigidBodies::add_soft(points, triangles, &SoftDesc)` fills a closed mesh with cells and returns its number, or `None` for an empty mesh or more than 8192 corners of cells. The mesh is in local space, `SoftDesc` puts it into the world.
- `SoftDesc`: mass, friction, bounce, size of a `cell`, `stiffness` in pascals, `fullness` (0 is a sponge, 0.45 keeps its volume), `damping` of wobbles, `yields` (the strain above which a shape stays, 0 for never) and `deepest` (the greatest strain that can stay).
- `soft_points` and `soft_normals` give the vertices of the mesh in world space and in its order, for `Renderer::pose` with a flexible mesh. `soft_moves` says whether that is needed.
- `hold_soft` fixes the corners near a point to the world or to a rigid body, `strike_soft` hits from outside. `soft_volume` is the share of the volume at rest.

## Solver
- Cells are boxes that share corners. In each of 4 small steps for each step of the rigid world (480 a second) every cell finds its turn from its edges, pulls its corners to its turned rest shape and corrects its volume. Corners weigh the same, so nothing starts to move or spin by itself, and no stiffness makes it unstable.
- A cell bent beyond `yields` takes the rest into its rest shape without a change of volume.
- Contact points lie on the surface of the mesh, about 0.7 cells apart, and are bound to the corners of their cell. They feel terrain, walls, bodies and the walker. Pushes go to both sides at once, with friction. A sleeping body wakes from a hard push.
- A still soft body sleeps and costs a search of its bounds, and nothing when the whole world rests.

## Why not the solver of rapier
Its soft bodies were tried first (0.36.1): they fell through height fields, their hull stood 0.11 to 0.24 m away from the mesh, and one ball took 1.0 ms with 73 particles and 5.7 ms with 331.

## Cost and limits
- A ball with 60 cells and 122 contact points takes 0.07 ms for a frame at 60 Hz. The `soft` example with 4 soft bodies and 7 rigid ones takes 0.9 ms on average (i7-12700K).
- Soft bodies do not feel each other, cloth or `add_pusher`, and do not float.
- Cells do not tear. A stiffness above what the mass allows in 1/480 s only gets as stiff as the sweep over cells can carry.

## Acceptance
- Tests: a ball flattens under 20 kg, keeps its volume within 6 % and comes back, a struck panel stays dented while the same panel without `yields` does not, a resting ball sleeps and follows a moved origin.
- `cargo run --release -p thrust-render --example soft -- --check --validation`.
