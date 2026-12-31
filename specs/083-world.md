# 083 World

## Goal
A game in plain Rust, without the editor, gives entities a place and a look and sees them, in OpenGL, Metal and Vulkan alike. `thrust-world` is optional. It knows `thrust-ecs` and `SceneHost`, no window, GPU or physics, so it also runs headless.

## Parts
| Component | Holds |
|---|---|
| `Pose` | Position, rotation and one scale, relative to the parent of `thrust-ecs` |
| `Model` | Mesh number, size per axis, visibility, motion, `shown` |
| `Light` | A `Lamp`, its place and directions relative to the pose |
| `Camera` | Field of view. It looks along -Z of its pose. With several, the oldest entity wins |

`Pose` and `Camera` have type data and are saved. Numbers of meshes belong to a loaded scene, so a game gives out `Model` anew after loading.

## Use
1. `Mirror::new(&mut world)`, once.
2. `follow(&mut world)` after every fixed step. With `thrust-app` this is `Show::stepped`.
3. `show(&mut host, part)` every frame, then `view(part, time, delta)` for the renderer. Frames lie between the last two steps.

- `leap(entity)` after the `follow` that saw a jump: no blending on the way. It counts for this entity alone, not for its children.
- `shift(shift)` when the origin moves, together with the poses of the world without a parent and `SceneHost::set_origin`.
- `forget()` after the scene was loaded anew: everything is added again.
- `models.id(entity)` gives the instance, for calls of the renderer that need it.
- A look of a game's own (particles, decals, boards) implements `Shown` and gets a `Follower<T>`: `add`, `place`, `remove`, and `needs_another` when a change cannot be made in place.

## Cost
- Only entities with a changed `Pose` or part are looked at. Entities in a family are looked at every step, because their parents may have moved.
- A resting entity makes no call to the renderer. Lists keep their size, so steady state allocates nothing.

## Acceptance
- `cargo test -p thrust-world`: blending, removal, families, replaced and hidden models, leaps, shifts, a new scene, lights and cameras on a carrier.
- `cargo run --release -p thrust-world --example tumble` drops boxes in a window. `-- --check` compares the same moment in OpenGL and Vulkan.
