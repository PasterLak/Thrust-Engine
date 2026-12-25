# 031 Large worlds

Status: places, physics, cloth, characters and the raster renderers are built and tested with OpenGL. `thrust-render`, bodies and ground patches are not. Answers Q5 of `decisions.md`.

## Goal
A world without edges. The picture and the physics are as exact a million kilometres from the centre as at the centre, and a solar system fits at its true size.

## Where precision is lost
- A 32 bit number has steps of 0.5 mm at 4 km, 8 mm at 100 km and 6 cm at 1000 km. Scenes, shaders, ray tracing structures and physics all use them.
- Rays end at 20 km (`FAR` in `common.slang`), so nothing larger or farther can be seen.
- Noise, fog, kept light and lamp cells are found by world position, so they jump when positions change their meaning.

## Exact places
`thrust_core::world::Place` is a cell of 1024 m with three `i64` and an offset inside it with three `f32`.
- Steps are never larger than 0.06 mm. The range is far beyond a galaxy.
- `Place - Place` is computed with whole cells first, so near differences are exact at any distance. Sums return to the right cell by themselves.
- Programs keep, save and send places. Everything that is drawn or simulated keeps `f32` relative to an origin.

`f64` alone was rejected: at the distance of Neptune its steps are 1 mm, which is visible in slow motion close to the eye.

## Origin
- A scene has an origin, a corner of a cell. All `Vec3` and `Affine3A` of scene, view, lamps, decals, particles and physics are relative to it.
- `Origin::follow` gives a `Shift` of whole cells when the eye is more than 1 km away from the origin. The program gives it between two frames to `Renderer::shift`, `RigidBodies::shift`, `Cloth::shift` and `Character::shift`, and moves its own eye by `Shift::meters`. Cloth needs the short distance: at 4 km the steps of a number already shake it.
- Sleeping bodies sleep on, although rapier wakes every body that is moved.
- A shift is not a cut: picture history, exposure, particles, kept light and shadows go on. Positions of the last frame are shifted too, so motion stays right.
- Positions on the GPU are shifted by the GPU, nothing is loaded again. The top ray tracing structure is built every frame anyway where things move, once more here. Bottom structures do not change.
- Patterns that follow the world add `Origin::anchor`, the origin within 16 km around the centre. Beyond that the pattern starts again, so once in 32 km it changes at a shift. Seeds of plants use their root rounded to 1/16 m, the grid of the sun shadows follows the anchor too.
- Particles keep the number of the origin they were born in, eight origins are remembered.
- `load_scene` starts at the centre, `set_origin` tells where the loaded scene lies.
- Two views far apart, such as split screen or a server with many players, need one origin each. Physics groups what is near together. This is a later step.

## Huge things
- A body (sun, planet, moon) is a `Place`, a radius in `f64`, a turn, a material and an air layer. It is not a mesh. Its centre and radius relative to the eye are found on the CPU in `f64`.
- Beyond 20 km a body is drawn with the sky, as a sphere met by each ray in a form that keeps precision when the radius is much larger than the height. Bodies cover each other by distance, are lit by the sun of the scene and throw shadows on each other.
- Near its surface, square patches of ground are real meshes with their own local centre. They are halved and joined by their size on the screen, and their count is fixed. Patches and sphere meet beyond the horizon of detail, where the difference is below a pixel.
- Gravity towards a body and an up direction per place belong to the physics, not to the renderer.

## Order of work
1. `Place` with property tests against exact whole numbers.
2. `shift` in `thrust-render`, `thrust-raster` and `thrust-physics`.
3. Bodies in the sky, with a solar system at true size as example.
4. Ground patches, landing from orbit without a loading screen.

## Acceptance
- A room is drawn at the centre, a million kilometres away and at the distance of Neptune: the three pictures are equal except for noise.
- A flight through 100 shifts shows no jump: each frame differs from the one before no more than in a flight without shifts.
- A stack of boxes sleeps and stays asleep through a shift.
- Frames without a shift cost nothing more and allocate nothing. The cost of a shift is measured with 100 000 instances: 1.6 ms more in that frame for OpenGL (`shifting --measure`).
- `cargo run --release -p thrust-gl --example shifting` compares pictures with and without a shift. The mean difference is below 0.05 of 255, the scene itself changes by 0.5 to 1.7 in half a second.
- `solar_system`: sizes on the screen agree with the angles computed in `f64`, from the ground of the Earth to Neptune.
