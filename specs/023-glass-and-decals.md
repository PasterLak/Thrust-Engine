# 023 Glass and decals

## Glass
- A material with `MaterialFlags::GLASS` lets light through. `color` (times the albedo texture) is what remains of white light after going in and out, `roughness` frosts it, `ior` bends it. An `ior` of 1.0 makes a thin pane: one sheet of triangles that does not bend but still mirrors like glass.
- `coat` on a thin pane is a mirror film: it raises the reflection at every angle by up to 0.3 of the way to a full mirror (`film` in `glass_common.slang`). Solid glass ignores it.
- Solid glass is a closed mesh with normals that point outwards. Put glass on `Glass` or `Shadowless` instances, otherwise it casts a full shadow and blocks bounced light.
- A pass of its own runs only when the scene has glass and only does work at pixels that show it. It follows one mirrored and one bent path, each through up to 8 surfaces, and shades what they meet with shadows, lamps and one soft bounce. Paths that carry little light get fewer shadow rays. Kept light is renewed in whole 8x8 tiles, 8 % of them each frame: single random pixels make nearly every group of the GPU wait for the slow branch. In the glass room of ThrustVrLab this took the pass from 3.0 to 1.7 ms with two eyes at 928x1024.
- `Visibility::Glass` lets the sun through: a thin pane throws a shadow in its colour, a solid lens a dark one with the gathered light inside (`glass_light.slang`). `Shadowless` glass throws none.
- Reflections on other surfaces see through glass without bending. The path tracer handles it exactly.

## Decals
- `SceneDesc::decals` holds `Decal`: a box that paints along its local z axis, x and y from -0.5 to 0.5, with a material and an opacity. Albedo with alpha, roughness, metal, normal map and emission of the material are used. Alpha comes from `name.alpha.png` beside the texture and needs `cutout`.
- `set_decal` fades one, zero switches it off. `add_decal` and `remove_decal` work while the scene runs, with places from `SceneRoom::decals`.
- They are applied where a surface is resolved, so camera rays, reflections, bounces, glass and the path tracer all show them. Surfaces that turn away from the axis fade out.
- A box tree (019) finds the decals of a point. It is rebuilt only when one changes. Snow covers them. Where several overlap, the one with the higher index is on top, and the 8 highest count.

## Limits
- Light through glass is found up to 7 m away and for the sun only, lamps cast no coloured shadows. Particles behind glass are hidden.
- Mirrors with a texture for roughness show as plain metal behind glass, and a frosted surface follows four bent paths instead of one.
- Behind glass there is no temporal reprojection of the bent image, so it is softer in motion.
- 1024 decals, 64 bytes each and 64 for the tree. They paint only `Still` and `Detail` instances, never plants, water, windows or glass.
- A decal whose material has `verge` above 0 is a rut: it also paints grass blades with that strength, and from opacity 0.3 blades higher than 12 mm over its middle 64 % are cut away, so the pressed ground shows. `cull.slang` sends only the clusters that touch a rut through the pipeline with `discard`. Blades of traced patches are flattened in `trample.slang`.

## Cost
RTX 3060 Ti, 1280x720: the example takes 3.33 ms of GPU time without glass and 4.14 ms with it, 0.79 ms of that in the glass pass. 1000 decals that cover the floor add 0.28 ms, most of it in the visibility pass. A scene without glass has no glass pass.

## Acceptance
`cargo run --release -p thrust-render --example glass -- --validation` compares a glass sphere, a tinted block, a clear and a frosted pane, and decals seen directly and in a mirror with the path tracer.
