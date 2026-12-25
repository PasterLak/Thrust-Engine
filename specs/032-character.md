# 032 Third-person character

## Goal
A person that walks, runs, jumps, falls and gets up in any game or editor, with little work to put it in. The crate `thrust-character` knows no window, renderer, physics world or global state.

## Design
- The game moves its own capsule. Each fixed step it gives `Contact` (place of the feet, real velocity, grounded) and `Input` to `Character::step` and gets `Outcome`: the wanted velocity, the camera, jump, landing speed and `falls` for a landing that is too hard.
- `Around` has two questions to the world: the ground under a foot, and the free share (0 to 1) of the way between two points for the camera.
- Input: `walk.x` right, `walk.y` ahead as the camera sees it, `look` in radians, `x` left, `y` up. A jump is accepted 0.12 s too early and 0.1 s too late.
- Animation: stand, walk and run by speed, rise and drop, crouch. Steps follow the real speed and standing feet are held, so they do not slide. Feet stand on steps, knees give at a landing, the head follows the view.
- `place` and `matrices` go to `Renderer::guide` and `actor`. Footsteps come as `LEFT_STEP` and `RIGHT_STEP`.
- `stand_along` gives the direction up, for small planets, ships and tunnels with their own gravity. Call it before `step` with the way from the centre to the feet. Speed, view and pose turn along with it. All places, velocities and turns stay those of the world. `Ground::height` is the share of the point along `up`. `Outcome::roll` goes to `Renderer::roll`, because `View` has no direction up of its own.
- `shift` follows a moved origin (`031-large-worlds.md`).
- `Memory` is plain data with type data. `restore` brings movement, camera and pose back after a save or a script reload.

## Falling
1. Make the ragdoll once from `Mannequin::bones`: `RigidBodies::add_ragdoll`, or `Doll` for a game with its own rapier sets.
2. Start it with `places()` and call `Character::fall`.
3. Each step: `flex` with `turns()` and fading strength, `Doll::brake` before the physics step, then `lie` with the places of the bones.
4. `rise` at the ground under the hips, then `step` again. The person gathers in a crouch for 0.75 s, during which input does not move it.

## Mannequin
Made by code at start: two smooth meshes, 17 joints, no files and no foreign licence. `without_meshes` is for servers. `scene_mesh`, `skin` and `materials` fit every renderer.

## Limits
- A step costs 2.8 us on an i7-12700K, the mannequin takes 10 ms to build and has 36 000 triangles (`third_person`).
- One body shape. Other models need the same joint names.
- Getting up is one movement for all lying poses.

## Acceptance
- `cargo run --release -p thrust-character --example small_planet` opens a window to play in. With `--check` it walks and jumps once around a planet of 9 m radius. A test compares such a walk with one on level ground.
- Tests of the crate: feet hold while walking and running, view directions, jump and landing, equal poses after `restore`, getting up. `Doll` falls and rests in a foreign rapier world.
- `cargo run --release -p thrust-character --example third_person` walks, climbs steps, runs, jumps, is knocked down and gets up, with no renderer problems.
