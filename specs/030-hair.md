# 030 Hair and fur

## Goal
Hair, fur and wool made of real strands, for animals and people, inside the same rays and passes as everything else.

## Design
- `Fur` in `thrust-asset` grows strands on any mesh: `density` per square metre, `length`, `thickness`, `joints`, `comb` (how far a strand leans over its length, in parts of the length), `curl` with `turns`, and `clump`. `grow(skin, cover)` takes a function that thins or shortens the coat from place to place. The same seed gives the same coat.
- A strand is a flat ribbon that narrows to a point, opaque, without an alpha test. `uv.x` runs from root to tip, the normal is that of the skin, turned towards the strand. The result is an ordinary mesh: it is instanced, moved and simplified like any other.
- `Strands` in `thrust-asset` turns given paths into hair, for hairstyles, brows and lashes: a ribbon with 1 side or a tube with 3 to 8. `corners(joints)` tells how many vertices a path adds, for influences and morph targets.
- `Tresses` in `thrust-physics` moves a few hundred guide strands. It is headless and deterministic: fixed steps of 1/120 s, kept lengths, a pull to the combed shape that weakens towards the tip, wind, and capsules (`Bead`) that hair stays out of. Points that start inside a bead keep their depth. `pose` writes one bone per joint, so the hair is an ordinary skinned actor.
- `Material::hair` shades it by the direction of the strand (`hair.slang`): soft light that wraps around the body of hair, a white highlight shifted to the root, a wide coloured one shifted to the tip, and light from behind that passes through. Contact occlusion is left out, the strands shade themselves. `roughness` sets the width of both.
- The direction is the gradient of `uv.x` over the triangle, so it follows curled strands.
- The direction takes the 8 bits of the metal channel, dithered over frames, no image is added. Rays that pass shadows, bounces and lamps treat hair like leaves: light reaches both sides.
- Put a mesh in a darker tone of the hair under it, so gaps look deep.

## Movement
- `Locks::choose` picks a few dozen strands that stand for the rest, `Locks::bind` ties every strand to its two nearest locks. The result is an ordinary skin with a bone for each piece of a lock, so the coat bends in the skinning pass and no shader is added. Bone 0 is the head and holds the roots.
- `Hair` in `thrust-animation` moves the locks: `sway(head, capsules, wind, delta)`, then `write(bones)` into `Renderer::actor`. Steps of 1/240 s keep each piece at its length and pull it towards its combed place, turned with the piece above it. `stiffness` tells how strongly, `drag` how the air slows it.
- Capsules stand for skull, neck and shoulders. A lock stays outside by its own width, the spread of the strands it carries, but never further than it was combed. Rubbing slows it.
- `Hair::style` lets a freshly grown coat fall under its weight once and keeps that shape, in the mesh too.
- Still hair stops: `is_still`, nothing to write, no work on the graphics card. A jump of the head by more than a metre starts anew.

## Lamps
Seen hair takes the same two highlights and the light from behind from up to 8 lamps (`hair_lamps.slang`), scaled by how much lamp light arrived, so shadows count without another ray. The path tracer samples one lamp with a shadow ray.

## Limits
- At most 400 000 strands for one call. Locks do not push each other, a coat pressed flat gets thinner. Only fur of `Fur::grow` can be bound.
- The sky gives soft light only. Strong lamps on fair hair come out up to a half darker than traced, light that passes between many strands is missing.
- Hair takes no coat, sheen or brushing, and has no traced reflections.
- OpenGL and Metal draw it as a plain material.

## Cost
RTX 3060 Ti, 1280x720, four coats with 1.0 million triangles that fill a quarter of the picture: 8.0 ms of GPU time against 3.4 ms bare, most of it shadow and bounce rays between strands. A flock of eleven sheep in ThrustVillage shares four coats. Without hair in view nothing is added.

A head of 268 000 triangles in 96 locks, RTX 3060 Ti at 1280x720: 7.4 ms for the frame at rest, 10.0 ms while it turns and the hair spreads over twice the picture. 0.25 ms of CPU time, 0.08 ms of skinning and 1.5 ms to build its ray structure again each frame. A structure that is only refitted made the same frame 20.1 ms, so hair counts a 25th of its triangles in the queue of rebuilds. 128 locks of 9 points: 0.32 ms of one core.

## Acceptance
`cargo run --release -p thrust-render --example fur -- --validation` draws wool, long fair and dark hair and a short coat, and fails when hair adds more than 4.5 of 255 to the mean difference to the path tracer.
`--example swinging` turns a head with long hair, blows at it and lights it by lamps, and fails when still hair does not rest or lamps differ by more than 9 of 255. Headless tests of `thrust-animation`: under 1 % of the points of a quickly turning coat are inside the head, roots stay in place, pieces keep their length, 30, 60 and 144 frames a second agree.
