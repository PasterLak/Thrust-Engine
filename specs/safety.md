# Safety

One row per `unsafe` module or function family. Reviewers reject `unsafe` that has no row.

| Location | Invariant | Upheld by | Tested by |
|---|---|---|---|
| `thrust-gpu` context, device | Handles come from the same live instance and device, required features are checked before use | Device creation is the only constructor, `Gpu` owns everything | ThrustVillage run with `--validation` |
| `thrust-gpu` memory, resources, upload | Mapped pointers stay inside their allocation, resources are freed only when the GPU is idle or done | Bounds checked before copies, owners in `Gpu` | ThrustVillage run with `--validation` |
| `thrust-gpu` accel | Build inputs and scratch outlive the build and meet alignment | Builds are submitted and waited for before buffers are dropped | ThrustVillage run with `--validation` |
| `thrust-gpu` commands | Recording happens between begin and end, declared reads and writes are complete | `Commands` borrow, barriers derived from declarations | ThrustVillage run with `--validation` |
| `thrust-gpu` swapchain | The window and its display connection outlive the surface, images are not used after recreation | The GPU context keeps a shared copy of the window, device idle before recreation | ThrustVillage run with `--validation` |
| `thrust-platform` message | Strings are null-terminated UTF-16 and outlive the call | Local vectors with a trailing zero | Not tested automatically |
| `thrust-gpu` dlss, neural | NGX parameters and features belong to one device and are released before it, resources outlive the evaluated frame | Owned by `Gpu`, released on idle, state reset after each evaluation | ThrustVillage run with `--validation --dlss quality` and `--neural 0.5` |
| `thrust-ngx-relay` | The target has nine word-sized arguments and the array holds nine values | `neural.rs` is the only caller | ThrustVillage run with `--neural 0.5` |
| `thrust-gpu` streaming, accel_batch | Copies target images no frame in flight reads, slots are reused only after the last frame that saw them, batch scratch outlives the batch | Retired images wait for all frames in flight, batches are submitted and waited for | ThrustVillage `--bench`, streaming tests |
