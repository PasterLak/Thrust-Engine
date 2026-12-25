# 004 Rendering

## Goal
A GPU-driven renderer in which ray tracing and upscaling are designed in from the first frame.

## Scene data
Instances, materials, meshes and lights live in persistent GPU buffers. The CPU sends only changes. The scene layout is shared by raster and ray tracing.

## Raster path
`Settings::raster` finds the primary surface with mesh shaders and leaves the rest to rays. Both see the same triangles at the same pixel centres, so only single pixels at triangle edges depend on the split.

1. `animate` moves every instance and drops those outside the view. An instance goes to raster when its triangles cover at least 3 pixels on average and the cluster budget has room. Instances below 8 pixels a triangle may use only half of the budget, so grass cannot push out terrain and houses. All others keep a mask bit that only primary rays test. The budget can therefore fill up without a hole in the image.
2. Clusters of at most 64 vertices and 124 triangles are tested against the view and the depth pyramid of the last frame. Hidden ones wait in a second list.
3. Visible clusters are drawn into a visibility buffer of 32 bits (cluster slot and triangle), opaque ones first.
4. The pyramid is built, the waiting clusters are tested again, and those that became visible are drawn.
5. Every traced instance marks the nearest distance it can have on a coarse screen grid. `gbuffer` traces a primary ray only where that distance is in front of the drawn depth, no further than that depth, takes the nearer hit and resolves its material in compute.

Raster cost grows with triangles and ray cost with pixels, so each gets what it is good at. Below 1 million internal pixels rays alone are faster, so the renderer skips raster there by itself. The limit is interpolated between the two sizes below. Measured on an RTX 3060 Ti in ThrustVillage, all passes of a frame:

| Internal size | Raster and rays | Rays alone |
|---|---:|---:|
| 1920x1080 | 38.60 ms | 38.91 ms |
| 864x486 | 10.94 ms | 10.79 ms |

The gain is small because grass and trees fill most of the view and stay on the ray path. 100 000 instances at 2560x1440 (`cargo run --release -p thrust-render --example crowd`) take 1.18 ms for primary visibility against 1.21 ms.

No level of detail is needed: dense distant meshes are traced.

- Clusters are built while a scene loads. The index buffer is reordered so a cluster is a range of triangles, shared with ray tracing.
- A flexible mesh with `SceneMesh::reach` above 0 goes to raster: no vertex may move further than `reach` from its first place, and its spheres grow by that. Use it for ground that is levelled. With 0 the mesh is always traced.
- Other deforming meshes, trampled grass and sieved studio materials are always traced, and so are meshes with dripping water while it rains.
- The grid needs a sphere that holds the moving mesh: 3 times the rest radius for deforming meshes, 1.5 times for trampled grass. A mesh that deforms further would lose pixels.
- Without mesh shaders the setting has no effect and every primary ray is traced.
- Both faces of a triangle are visible, as in ray tracing, so there is no cone or back-face culling.

`028-direct-light.md` describes the path without rays. Clustered lighting is not built, and the device must offer ray query even when no ray is cast.

## Contract for temporal techniques
Every view provides jitter, unjittered matrices for the current and previous frames, motion vectors for all moving geometry, linear depth, exposure and a reset flag. Render and output resolution are always separate values. `Renderer::resize` changes the output size at run time, with the GPU idle. This contract exists from M4, because adding it later means touching every material.

## Texture filtering and sharpening
- Compute shaders choose mips from ray cones and take up to 16 samples along the stretched axis (`Settings::anisotropy`).
- After upscaling, contrast-adaptive sharpening (RCAS) runs with `Settings::sharpness`. 0 turns it off.

## Ray tracing
- Static meshes: compacted bottom-level structures built once. Deforming meshes: refit, with periodic rebuild. Top level: rebuilt each frame, on async compute where available.
- Ray query in compute comes first. Ray tracing pipelines are added when material variety makes them faster.
- Order of features: shadows, ambient occlusion, reflections, direct lighting with reservoir resampling, global illumination, reference path tracer.
- Global illumination has two tiers: resampled path tracing, and a radiance cache for weaker GPUs.
- The path tracer is the ground truth used to judge every approximation.
- Each effect has a ray budget and a raster fallback.

## Cheaper lighting
All four are off by default.
- `Settings::shared_bounce` traces one bounce per 2x2 pixels, filters it at that size with steps 4 and 8, and picks it up per pixel by depth and normal. The full-size filter then takes three steps instead of five. It has no effect together with resampling, path tracing or ray reconstruction.
- `Settings::lean` filters with 4 neighbours instead of 8 and takes the sea bed without fine detail where a pixel covers more than 0.15 m.
- `Settings::sky_rate` renews the cloud map so many times a second instead of once in 16 frames, so its cost does not grow with the frame rate.
- `Settings::sea_rate` moves the waves at most so many times a second. Foam fades by the time since the last step.

## Reservoir resampling
`Settings::resampling` reuses the bounce and lamp samples of the last frame and of three neighbours (24 bytes a pixel, two buffers, freed when off). Reservoirs are stored before the final visibility ray, storing them after it darkens the image.

## Reference path tracer
`Renderer::trace_paths(true)` adds one path a pixel each frame at output resolution, up to seven segments, with the real lens blur. A moved camera starts over. The sum (16 bytes a pixel: colour and squared brightness) is freed when it stops. `path_filter.slang` averages neighbours whose 3x3 surroundings differ by no more than the measured noise, so detail stays and the filter fades out as samples add up. It reuses surface shading, room light and fog from the real-time path.

## Lens and display
- `Settings::motion_blur` and `depth_of_field` share one gather pass after upscaling, steered by the fastest motion and widest blur of 16 pixel tiles. Focus follows the image centre, or `Renderer::focus_at`. Off costs nothing.
- `Settings::paper_white` selects scRGB output at that many nits. `apply` returns an error and stays in SDR when the surface has no such format.

## Upscaling
`thrust-upscale` defines one small interface: capabilities, optimal render size for a quality mode, and a graph pass from the contract inputs to an output image.

| Provider | Role |
|---|---|
| Native TAA upscaler | Always available, reference for tests |
| DLSS Super Resolution | First vendor provider, on RTX hardware |
| DLSS Ray Reconstruction | Replaces the denoiser when ray tracing is on |
| FSR, XeSS | Later, same interface |
| DLSS 5 neural rendering | Later, separate pass after lighting, see below |
| Frame generation | Later, needs ownership of presentation and pacing |

Vendor SDK libraries are loaded at run time, are optional, and are never committed. A missing library selects the native upscaler. NGX is used directly (D28).

## Vendor features on older GPUs
The development machine is an RTX 3060 Ti. NVIDIA lists Super Resolution, DLAA and Ray Reconstruction for the RTX 30 series, and lists DLSS 5 neural rendering for the RTX 50 series only. Users have run it unofficially on older cards, with a high reported cost.

- Support is decided by asking the SDK and trying to create the feature, never by a list of GPU names.
- Three states: `supported`, `experimental` and `unavailable`. `experimental` means that the vendor does not list the GPU but creation succeeds. It is off until the project or user enables it.
- Experimental features are timed at start-up. The measured cost is reported, and a failure returns to the normal path without a restart.
- The engine does not ship, patch or download modified vendor libraries. A user may supply a library, under the vendor's licence.
- The neural pass is a graph stage with a small interface, so another model can fill it on any GPU.
- Newer upscaler models cost more on the RTX 30 series. The model is a setting, and the default is chosen from measured time.

## Denoising
Ray-traced signals pass through one denoiser interface. The built-in one is a spatiotemporal filter. Ray Reconstruction (`Settings::ray_reconstruction`) bypasses it and reads albedo, specular, normal, roughness and hit distance guides. It needs a DLSS mode, whose render size is fixed.

## Quads
A flat list of shapes over the finished picture, for interfaces. `set_quads` fixes the largest count, the atlas and the size of a second picture, the sheet, that may be painted during a frame. `quads()` returns the list: clear it, push `Quad`s in drawing order, and one instanced draw paints them after tone mapping. Nothing is allocated per frame, and quads above the limit are dropped and counted.
- A quad is 64 bytes in pixels of the screen: a corner and two edges, so rectangles, lines and triangles share one shape, a clip rectangle, two colours from top to bottom, a border and a radius.
- `filled` takes a picture from the atlas (`Sharp` or `Smooth`) or the sheet. It is multiplied by `border` first and by `colors` last. `washed` removes saturation and brightness in between.
- `glowing` adds light instead of covering. Blending is premultiplied and works on display values, as image editors do.
- Text is one `Sharp` quad per letter. Fonts, layout and input belong to the caller.

## Sprites
Instanced quads in the world for shots, fire, smoke and marks on the ground. `set_sprites` fixes the largest count, the noise picture and the glow. `sprites()` returns the list: clear it, push flat marks, call `end_flat`, push the rest from far to near. Nothing is allocated per frame, and sprites above the limit are dropped and counted.
- One premultiplied draw covers both kinds: alpha 0 adds light, alpha above 0 hides what is behind. A second draw covers flat marks.
- They are drawn into the light before the upscaler, tested and softened against `depth`, and lower the temporal confidence where they cover, so no motion vectors are needed.

## Acceptance
- 100 000 visible instances within the budgets in spec 009.
- Raster and path-traced images of test scenes stay within a recorded error threshold.
- Changing the upscaler at run time causes no validation messages.

`Settings::fill` (0 by default) adds that share of the sky light above a surface to the traced light, dimmed only by contact occlusion. It is not physical: games with a flat ambient use it to keep sides that face away from the sun readable.

## Start and change of scenes
- `Renderer::prepare` compiles on a thread and returns at once. `Gpu::pipelines_ready` tells when the renderer may draw a scene, `render_interface` draws only quads until then. `Renderer::new` waits.
- Its `MaterialFlags` name everything the program will ever use (`TEXTURED` for materials without a special surface). The rest is cut out of the shaders by a specialization constant. `load_scene` refuses a scene that needs more. Empire at first start without any cache: 83 s with all features, 15 s with its own.
- A prepared renderer compiles the window and path tracing passes when a scene or setting first needs them.
- `Gpu::keep_pipelines` keeps the compiled pipelines in one file, 4 MB for Empire. A damaged file or one of another driver is ignored.
- `load_scene` frees the scene before it. Everything made between `open_group` and `close_group` is released together, and a memory block is freed with its last resource.
- `Gpu::set_pacing`: `Latest` (default), `Steady` waits for the display, `Immediate` may tear.
- `Renderer::roll` tilts the camera, `flash` brightens the picture for a moment.
