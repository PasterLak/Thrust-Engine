# Safety

One row per `unsafe` module or function family. Reviewers reject `unsafe` that has no row.

| Location | Invariant | Upheld by | Tested by |
|---|---|---|---|
| `thrust-gpu` context, device | Handles come from the same live instance and device, required features are checked before use | Device creation is the only constructor, `Gpu` owns everything | ThrustVillage run with `--validation` |
| `thrust-gpu` memory, resources, upload | Mapped pointers stay inside their allocation, resources are freed only when the GPU is idle or done | Bounds checked before copies, owners in `Gpu` | ThrustVillage run with `--validation` |
| `thrust-gpu` accel | Build inputs and scratch outlive the build and meet alignment | Builds are submitted and waited for before buffers are dropped | ThrustVillage run with `--validation` |
| `thrust-gpu` commands | Recording happens between begin and end, declared reads and writes are complete | `Commands` borrow, barriers derived from declarations | ThrustVillage run with `--validation` |
| `thrust-gpu` heap | Images that share memory are never used at the same time, and their first use discards the old content | Places come from the lifetimes in the graph plan, fresh images start from an undefined layout | Random placement tests, ThrustVillage run with `--validation` |
| `thrust-gpu` sync, raster | One barrier covers every declared use, indirect arguments stay inside their buffer, attachments match the pipeline formats | Barriers come from the graph plan, offsets are constants checked by a test | Random graph test, ThrustVillage and `crowd` run with `--validation` |
| `thrust-gpu` swapchain | The window and its display connection outlive the surface, images are not used after recreation | The GPU context keeps a shared copy of the window, device idle before recreation | ThrustVillage run with `--validation` |
| `thrust-jobs` loops, graph, latch | A job header and the borrowed closure outlive every job that points to them | The caller waits for the latch before it returns or unwinds, releasing the latch is the last access of a job | Miri with Tree Borrows, `tests/jobs.rs` |
| `thrust-jobs` pool | Only the thread that holds a lane uses its queue | Worker lanes belong to one thread, guest lanes are claimed with an atomic flag, `Seat` is not `Send` | Miri, guest test |
| `thrust-jobs` queue | A stolen job may be read while its slot is reused, and such a read is discarded | Known property of `crossbeam-deque`. Miri reports it as a race, so the queue overflow test is off there | Overflow test outside Miri |
| `thrust-ecs` archetype, chunk, sparse, structure | Columns stay inside the chunk and are aligned, every live row is initialized once, a value is dropped once | Layout computed in one place, type-erased copies use the registered size, a panic in a destructor aborts | Randomized model test, Miri |
| `thrust-ecs` query | Items of one query never alias, and a state is used only with its own world | Aliases rejected when the query is built, world id checked, mutable iteration borrows the query, parallel ranges are disjoint, ticks are atomic | Miri, schedule tests |
| `thrust-ecs` schedule, param, resource | Systems that run together have disjoint access, exclusive systems and sync points run alone | Conflicts without an order are build errors, sync points depend on all earlier systems | One and many workers give one hash, Miri |
| `thrust-ecs` snapshot | A loaded row is dropped only for the columns that were written, and every entity marked alive has one row | `NewRow` undoes an unfinished row, `Loading` empties the world after any error or panic, indices from the input are checked | Every cut and every altered byte of a snapshot under Miri |
| `thrust-ecs` commands | Each recorded command is read once with the type it was written with | The function pointer is stored with the payload, the cursor moves before the call, the rest is dropped with the buffer | Release test, Miri |
| `thrust-platform` message | Strings are null-terminated UTF-16 and outlive the call | Local vectors with a trailing zero | Not tested automatically |
| `thrust-gpu` dlss, neural | NGX parameters and features belong to one device and are released before it, resources outlive the evaluated frame | Owned by `Gpu`, released on idle, state reset after each evaluation | ThrustVillage run with `--validation --dlss quality` and `--neural 0.5` |
| `thrust-ngx-relay` | The target has nine word-sized arguments and the array holds nine values | `neural.rs` is the only caller | ThrustVillage run with `--neural 0.5` |
| `thrust-gpu` streaming, accel_batch | Copies target images no frame in flight reads, slots are reused only after the last frame that saw them, batch scratch outlives the batch | Retired images wait for all frames in flight, batches are submitted and waited for | ThrustVillage `--bench`, streaming tests |
