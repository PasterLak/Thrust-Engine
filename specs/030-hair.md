# 030 Hair and fur

## Goal
Hair, fur and wool made of real strands, for animals and people, inside the same rays and passes as everything else.

## Design
- `Fur` in `thrust-asset` grows strands on any mesh: `density` per square metre, `length`, `thickness`, `joints`, `comb` (how far a strand leans over its length, in parts of the length), `curl` with `turns`, and `clump`. `grow(skin, cover)` takes a function that thins or shortens the coat from place to place. The same seed gives the same coat.
- A strand is a flat ribbon that narrows to a point, opaque, without an alpha test. `uv.x` runs from root to tip, the normal is that of the skin, turned towards the strand. The result is an ordinary mesh: it is instanced, moved and simplified like any other.
- `Material::hair` shades it by the direction of the strand (`hair.slang`): soft light that wraps around the body of hair, a white highlight shifted to the root, a wide coloured one shifted to the tip, and light from behind that passes through. Contact occlusion is left out, the strands shade themselves. `roughness` sets the width of both.
- The direction takes the 8 bits of the metal channel, dithered over frames, no image is added. Rays that pass shadows, bounces and lamps treat hair like leaves: light reaches both sides.
- Put a mesh in a darker tone of the hair under it, so gaps look deep.

## Limits
- At most 400 000 strands for one call. Strands do not move on their own and do not collide. A deforming mesh with fur has to pose every vertex of it.
- Highlights and light from behind come from the sun only, lamps and the sky give soft light.
- Hair takes no coat, sheen or brushing, and has no traced reflections.
- OpenGL and Metal draw it as a plain material.

## Cost
RTX 3060 Ti, 1280x720, four coats with 1.0 million triangles that fill a quarter of the picture: 8.0 ms of GPU time against 3.4 ms bare, most of it shadow and bounce rays between strands. A flock of eleven sheep in ThrustVillage shares four coats. Without hair in view nothing is added.

## Acceptance
`cargo run --release -p thrust-render --example fur -- --validation` draws wool, long fair and dark hair and a short coat, and fails when hair adds more than 4.5 of 255 to the mean difference to the path tracer.
