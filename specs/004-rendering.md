# 004 Rendering

## Goal
A GPU-driven renderer in which ray tracing and upscaling are designed in from the first frame.

## Scene data
Instances, materials, meshes and lights live in persistent GPU buffers. The CPU sends only changes. The scene layout is shared by raster and ray tracing.

## Raster path
1. Compute culling of instances, then of meshlets.
2. Two-phase occlusion culling against a depth pyramid.
3. Indirect draws, or mesh shaders where available.
4. A visibility buffer, with materials resolved in compute.
5. Clustered lighting.
6. Transparent pass, temporal resolve, post-processing.

Start with a depth prepass and G-buffer in M4. Move to the visibility buffer when a benchmark shows a gain.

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

## Acceptance
- 100 000 visible instances within the budgets in spec 009.
- Raster and path-traced images of test scenes stay within a recorded error threshold.
- Changing the upscaler at run time causes no validation messages.
