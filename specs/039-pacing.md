# 039 Pacing: low latency and frame generation

## Goal
A key press is on the screen as soon as the machine allows, and a second picture between two rendered ones makes motion smoother without spoiling that.

## Settings
`Gpu::set_latency(Latency)`, at any time between frames. How pictures meet the refresh stays with `Gpu::set_pacing` (`Latest`, `Steady`, `Immediate`, spec 004).

| Field | Values | Meaning |
|---|---|---|
| `mode` | `Off`, `On`, `Boost` | `Boost` also asks the driver to keep the clocks up, where it can |
| `frame_limit` | pictures a second | Rendered frames, not generated ones |
| `vendor` | `true` | `false` uses the path of the engine although the driver has its own |

`Settings::generate_frames` turns on frame generation. The default of everything is off, and off means the same calls in the same order as without this spec.

## Low latency
The wait happens at the end of `submit_and_present`. A program that returns to its event loop then reads input right after the wait, so no program has to change. Work between `submit_and_present` and the next input adds to the latency.

Path of the engine, on every GPU:
1. Wait for the frame before the last one, so at most one frame is queued.
2. The last frame ends one GPU time after both its submission and the end of the frame before it. Start the next one so early that its commands arrive at that moment: the longest CPU time of the last eight frames and a margin before the end.
3. With `Steady`, the last picture is shown a whole number of refreshes after the last one whose time is known (`VK_KHR_present_wait`). Start the next one so that it is finished one refresh later. The margin grows after a missed refresh and shrinks slowly. At most one frame waits for its refresh, otherwise the driver blocks inside other calls and the CPU time cannot be measured. Without the extension only step 2 applies.

With `VK_NV_low_latency2` and any pacing but `Steady` the driver chooses the moment (`vkLatencySleepNV`), and the frame carries its markers. With `Steady` the driver left two pictures queued (50.0 of 50.1 ms, RTX 3060 Ti, driver 591.86), so the engine paces that itself. AMD's `VK_AMD_anti_lag` is not used, see D101.

`Gpu::watch_presents(true)` records for each picture when its input was read and when `vkWaitForPresentKHR` returned. `Gpu::take_presents` hands the records out.

## Frame generation
Runs in `thrust-render` on any GPU, from the picture without interface, motion vectors and depth. No vendor library, see D100.
1. `flow` moves every pixel of the new frame half its way back and keeps the nearest one at each place. Pixels of the old frame that do not move by themselves are moved half a camera step forward and fill places the new frame hides.
2. `between` reads both pictures along that motion. Where the old depth shows that a place was covered, it uses only the new picture, and the other way round.
3. Panel (`show_overlay`) and sheet are drawn afterwards on both pictures, so the interface never bends.

- No picture is generated after a cut, a reset or a change of size, below 40 rendered frames a second (until 45 are reached again), with HDR output, with panes and in a headset.
- With `Steady` it needs a display of more than 80 Hz, because half of the refreshes are left for rendered frames, and the waiting rule of the engine runs even with `Off`, because the longer row of images would add 17 to 33 ms. With the other pacings a slower display drops what it cannot show.
- Shadows, reflections, particles, water and rain have no motion vectors of their own. They are blended.
- `DLSS` frame generation can replace the two passes: the inputs are the same, and `Commands::show_before` takes the picture of any source.

## Presentation
With generation on, a thread owns the moment of each present and a second queue of the same family. The frame acquires both swapchain images and fills them, the thread waits until the GPU is done, shows the generated picture and the rendered one half a frame later. Everything that needs an idle device first waits for this thread. A GPU with one queue has no frame generation.

## Measured
RTX 3060 Ti, driver 591.86, display of 60 Hz, window of 640x360 without focus. Milliseconds from reading input to the return of `vkWaitForPresentKHR`, median and 99 %. GPU-bound renders 2560x1440 in 9.7 ms, CPU-bound spends 12 ms.

| Load, pacing | Off | Engine | Driver | Off, generating | Engine, generating |
|---|---|---|---|---|---|
| GPU, `Latest` | 28.6, 33.2 | 10.6, 12.6 | 11.7, 13.2 | 32.6, 35.5 | 17.5, 20.8 |
| GPU, `Steady` | 50.0, 50.2 | 10.7, 20.3 | uses engine | off at 60 Hz | off at 60 Hz |
| GPU, `Immediate` | 29.1, 30.2 | 11.0, 14.8 | 12.3, 13.9 | 32.9, 38.7 | 19.0, 21.0 |
| CPU, `Latest` | 14.0, 14.6 | 14.0, 14.4 | 14.0, 14.5 | 20.4, 21.5 | 20.4, 21.4 |
| CPU, `Steady` | 50.1, 50.2 | 15.7, 18.5 | uses engine | off at 60 Hz | off at 60 Hz |

The frame rate stays the same within 2 %. `Boost` is no faster than `On` here. Generation adds 6 to 8 ms: half a frame and its own work. At 1920x1080 it takes 0.73 ms, at 2560x1440 the rendered rate falls from 104 to 93 a second and 186 pictures are handed over. The time between pictures has a deviation of 0.3 to 0.6 ms, 1.2 to 1.4 with `Immediate`.

The generated picture is 1.93 of 255 off the rendered middle one, where two runs at different rates already differ by 1.85. Blending is 3.51 off. Where the picture moves it is 4.7 against 18.0.

## Acceptance
- `cargo run --release -p thrust-render --example pacing` prints the time from input to screen for all modes, GPU-bound and CPU-bound.
- `cargo run --release -p thrust-render --example between -- --validation` compares generated pictures with rendered ones and fails when they are not closer than plain blending.
- No heap allocation per frame, counted by `pacing` over all threads, no validation messages. A switch of generation declares the passes again and allocates once.
