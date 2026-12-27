# 074 Stills

## Goal
Pictures and film frames where quality matters and time does not, from the same scenes, materials and cameras as the real-time picture. A game, a tool or a script asks for one call and gets a finished picture.

## Design
- Paths are the ones of the reference path tracer (004). `PathSettings` holds what used to be constants. `Renderer::set_paths` changes them at run time, also for a photo mode, and starts the sum over. `PathSettings::default()` keeps the old values, `PathSettings::fine()` is for stills.

| Field | Default | Fine | Meaning |
|---|---|---|---|
| `bounces` | 7 | 32 | Longest path, at most 64 |
| `panes` | 12 | 32 | Glass surfaces crossed, at most 64 |
| `detailed_bounces` | 2 | 5 | Hits that take normal maps, relief and decals |
| `room_bounces` | 3 | 8 | Hits that see furnished rooms behind windows |
| `sure_bounces` | 3 | 8 | Hits before a path may end by chance |
| `brightest` | 14 | 150 | Limit for light after the first hit, against single bright pixels. Lower is calmer and darker |
| `spread` | 0.02 | 0.006 | Width of rays after a rough bounce, picks the mip |
| `fine` | off | on | Sharper mips, relief up to 60 m with 64 steps |
| `denoise` | 0.4 | 0.15 | Strength of the built-in filter, 0 turns it off |
| `first_sample` | 0 | 0 | Where the random sequence starts |

- `Renderer::render_still` waits until textures and exposure are settled, gathers light, and returns pixels, linear light, samples and noise. It stops at `StillDesc::samples`, at the wanted `noise`, or when the caller's closure returns false. The world stands still meanwhile. Sky, exposure, fog, bloom, lens blur and picture filters are those of the renderer.
- Several paths a pixel run in one frame, as many as fit in 250 ms and at most 16, so the rest of the frame costs less for each path and Windows does not stop the card.
- Noise is the mean relative standard error over all pixels, measured from the sums. It halves with four times the samples.
- Two runs with `first_sample` 0 and N over N samples each average to one picture of 2 N samples. That splits long work over turns or machines.
- `Renderer::develop` takes linear light and gives the finished picture. A program joins runs or cleans the light in between.
- `save_hdr` and `save_pfm` keep linear light. The engine holds no external denoiser. The example starts Open Image Denoise from Intel when `--denoiser` names its program.
- Cards that can sort rays by material do so (078).
- The fine texture path is compiled only into the path shader, the other shaders do not change.

## Limits
- Needs ray tracing. No HDR display output, one camera.
- Particles are not visible, as in 020. No motion blur by paths: the shutter is closed.
- The picture has the size of the renderer's output.

## Program
`cargo run --release -p thrust-render --example still -- [model.gltf] --out picture.png` renders a glTF file with separate buffers and textures, or a built-in scene, and writes `.png` and `.hdr`. Options: `--size W H`, `--samples`, `--noise PERCENT`, `--quick`, `--bounces`, `--panes`, `--brightest`, `--denoise`, `--first`, `--backdrop FILE.hdr`, `--hour`, `--eye X Y Z`, `--target X Y Z`, `--fov DEGREES`, `--aperture`, `--focus METRES`, `--denoiser PROGRAM`. Plain colours of glTF materials are not read, only textures.

## Acceptance
`still --check --validation` fails unless noise halves from 32 to 128 samples, a repeated run gives the same light within 0.2 %, other samples differ, and developed light gives the direct picture within 0.5 of 255.
