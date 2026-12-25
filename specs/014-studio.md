# 014 Studio

## Goal
Stylized scenes on a plain background, such as Hole Divers, without the outdoor sky and weather. Off by default. Without it nothing changes.

## Design

### Lighting
- `Renderer::for_studio` creates the renderer in this mode, `set_studio` changes its values every frame and does nothing in a normal renderer. The mode is a pipeline constant (`STUDIO`), so the driver removes all of it from the shaders of other projects.
- It replaces the sky by a flat colour. Rays that leave the scene see `ambient`, the camera sees `sky`.
- One directional light with its own direction, colour and angle. `lamps` scales the light sources like the night does outdoors.
- Exposure is fixed and the output curve is plain gamma 2.2, so a colour in equals the same colour on screen. No clouds, fog, wet ground or vignette. Bloom takes only light above 1.1.
- Indirect light is `ambient` itself, darkened by contact occlusion. No bounce rays are traced.
- Surfaces without indirect light still receive 80 % of `ambient`, so shadows stay flat.

### Haze and beam
- `Studio::haze` blends lit surfaces towards a colour by their height: `1 - exp(-(y - height) * density)`. The background stays clean.
- `Studio::beam` adds a vertical column of light that is bright where it faces the camera and fades to its sides. It is computed per pixel, so it has no noise. Radius 0 turns it off. Colours of haze and beam are display values. The haze is mixed in linear light, the beam is added in display space.
- Cutouts choose their texture level from the real texel density of the triangle, so large foliage cards keep single leaves.

### Materials
They need a studio renderer. A normal renderer ignores these flags.

| Flag | Effect |
|---|---|
| `GLOW` | unlit, `color` times texture times `emissive` |
| `INK` | with `GLOW`: black unless the pit glows |
| `PIT` | radial gradient around `pit_center`, dark or glowing with `pit_glow`. In the glowing state shadows appear as light with `shadow_glow` |
| `PORTAL` | animated swirl on a quad, `albedo` is the pattern |
| `SHELL` | only back faces are visible, for outlines from an inflated mesh |
| `VEIL` | soft see-through dot, see below |

`PORTAL` and `SHELL` are tested per ray like cutouts, with noise that changes every frame. Use them on `Shadowless` instances.

A `VEIL` material goes on an octahedron of radius 1 with `Visibility::Veil`. It is drawn as a ball of radius 0.577 whose cover falls from `emissive` in the middle to 0 at the edge, squared. `color` is a display value. With `GLOW` it adds light instead of covering. Veils are gathered by one extra camera ray in `compose`, so they have no noise, no shadow and no reflection.

### Drift
`Motion::Drift` moves small instances on the GPU: they rise and fade in and out over `life`, circle the origin with `turn` and wander by `wander`. 10000 dots cost no CPU time.

### Input
`Key::Interact` is E, `Key::Crouch` is left Ctrl, `Key::SecondClick` the right mouse button, `Key::MiddleClick` the middle one, `Key::Extra` is Q. `Input::scroll` holds the wheel lines of the frame.

## Acceptance
- The picture and the frame time of other projects do not change.
- Hole Divers `view` matches the reference screenshots of its original.
- `thrust-gpu` works without the `dlss` feature: the Vulkan loader stays loaded as long as the context.
