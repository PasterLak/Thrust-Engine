# 031 Large worlds

Status: places, physics, cloth, characters and `thrust-render` and the raster renderers are built, globes in the sky and landing on them too. The raster part is tested with OpenGL and Metal. Answers Q5 of `decisions.md`.

## Goal
A world without edges. The picture and the physics are as exact a million kilometres from the centre as at the centre, and a solar system fits at its true size.

## Where precision is lost
- A 32 bit number has steps of 0.5 mm at 4 km, 8 mm at 100 km and 6 cm at 1000 km. Scenes, shaders, ray tracing structures and physics all use them.
- Rays ended at 20 km, so nothing larger or farther could be seen. `FAR` in `common.slang` is now 100 000 km, farther things are globes in the sky.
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
- In the raster renderers particles keep the number of the origin they were born in, eight origins are remembered. In `thrust-render` the GPU moves them.
- `thrust-render` moves instances and particles with one compute pass before the changes of the frame are copied. Everything the program passes for that frame is relative to the new origin already. The program moves its own lists, such as `Guides`, smoke places and the view, by `Shift::meters`.
- `load_scene` starts at the centre, `set_origin` tells where the loaded scene lies.
- Two views far apart, such as split screen or a server with many players, need one origin each. Physics groups what is near together. This is a later step.

## Huge things
- `Globe` (sun, planet, moon) is a `Place`, a radius in `f64`, a turn, colours with blotches, bands or clouds, air and a ring. It is not a mesh. Way and height relative to the eye are found on the CPU in `f64`, the shader works in radii and never subtracts large numbers.
- `Space` holds up to 16 globes, the star that lights them and `air`, the share of the own sky from 1 on the ground to 0 in a vacuum. `Renderer::set_space` takes it. The sun of the scene then comes from the star, with eclipses and the night side. `GlobeTable` in `thrust-scene` sorts and packs the globes for every renderer. In `thrust-render` clouds, fog and the measured exposure fade with `air` too, and in a vacuum the exposure is fixed.
- Globes are drawn with the sky, near ones cover far ones, throw shadows on each other and on their ring. A globe below one pixel keeps its brightness as a point. All distances get the same light, as an adapted eye sees it.
- The scene keeps +Y as up, so a landing place lies on the side of the globe that looks to +Y.
- `Ground` gives a globe a real surface: `Renderer::set_ground` takes the globe and a `Relief`, which returns height and colour for a direction and a cell size. `Rough` is a ready one with land, mountains, hills and sea. Its sea is drawn with twelve wave trains from 23 m to 0.4 m, short ones fade with distance. `thrust-render` turns the lost ones into roughness.
- `Forest` halves the six sides of a cube around the globe into patches of 32 by 32 cells by distance. Three threads build them in `f64`, each patch keeps 16 bit numbers around its own centre, which lies on the surface: around sea level a plateau of 2 km would get steps of 7 cm and slits between patches. The pool is fixed (1280 patches, 50 MB), the oldest unseen patch goes first. When it is full, the reach of fine patches shrinks, so a pool of 512 still shows the finest ground under the eye.
- A patch slides to the shape of its parent before it is replaced, so there are no jumps and no cracks. A missing patch leaves its parent visible, skirts close the gap. With 1280 patches a test finds no gap between neighbours, with 1024 up to 20 of a tenth of a cell. `Forest::finish` gives the same patches on every machine, and the reach shrinks once in three frames, because a place is free only two frames after its last use. A reach below 1.7, as with 512 patches, lets levels two steps apart touch, which leaves gaps up to a third of a cell behind the skirts. `finish_ground` waits for all patches after a jump of the camera.
- Ground beyond 3 km is drawn first with its own depth range, then the sky, then the depth is cleared for the scene. The near layer reaches 6 km, so both overlap.
- In `thrust-render` the pool is reserved by `SceneDesc::ground_patches`, because every patch has its own ray tracing structure and instance. The GPU slides the vertices (`soil.slang`) and builds a structure again when its patch is new. While a patch only slides, the structure is refitted. Patches that keep their shape cost nothing. One patch takes 0.2 MB, most of it the structure: 1024 patches need 194 MB. Shadows, reflections and bounced light see the ground without extra maps.
- `Ground::above` tells how high a place is above the ground. `RigidBodies::follow_ground` with `GroundTiles` keeps at most 64 colliders of 32 by 32 m around the given places, so bodies roll on the same ground that is drawn (within 2 cm).
- The ground throws shadows: near ones into the shadow pages, far ones into one map of 2048 by 2048 (8 MB, only with a ground) over at least 16 km around the eye. It is drawn again when the eye has moved 4 % of its reach, the star has moved or new patches have come. Things in the scene stand in the shadow of a mountain too. Cost 0.1 to 0.2 ms.
- `Globe::pull` gives the gravity at a place, `RigidBodies::set_pull` and `Cloth::set_pull` take it. `Doll` keeps the gravity of the foreign set, the character has its own in `Settings::gravity` and stands along any direction (`032-character.md`).

## Order of work
1. `Place` with property tests against exact whole numbers.
2. `shift` in `thrust-render`, `thrust-raster` and `thrust-physics`.
3. Bodies in the sky, with a solar system at true size as example.
4. Ground patches, landing from orbit without a loading screen.

## Acceptance
- A room is drawn at the centre, a million kilometres away and at the distance of Neptune: the three pictures are equal except for noise.
- A flight through 100 shifts shows no jump: each frame differs from the one before no more than in a flight without shifts.
- A stack of boxes sleeps and stays asleep through a shift.
- Following an earth from 2 m above the ground costs 82 us a frame (`cargo run --release -p thrust-scene --example measure`), because directions of a patch are computed once.
- Frames without a shift cost nothing more and allocate nothing. The cost of a shift is measured with 100 000 instances: 1.6 ms more in that frame for OpenGL (`shifting --measure`).
- `cargo run --release -p thrust-render --example moving_origin` compares traced light and shadow maps by day, at night and in snow with and without a shift, with a guided and an added object, a lamp, a decal and particles. The mean difference stays below 0.3 of 255. With `--measure` a shift of 99 302 instances costs 0.04 ms on an RTX 3060 Ti.
- `cargo run --release -p thrust-gl --example shifting` compares pictures with and without a shift. The mean difference is below 0.05 of 255, the scene itself changes by 0.5 to 1.7 in half a second.
- `cargo run --release -p thrust-gl --example solar_system`: sizes on the screen agree with the angles computed in `f64` within 1 % and 1.5 pixels, from the ground of the Earth to Neptune.
- `cargo run --release -p thrust-render --example traced_planets` checks the same views with ray tracing within 1 % and 2 pixels.
- `cargo run --release -p thrust-gl --example landing`: from 400 km down to 1.8 m on an earth and a moon. Between two frames of a descent the picture changes by less than 1 of 255. With `--measure` a frame takes 1.3 to 3.3 ms at 1280x720 on an RTX 3060 Ti, and all patches after a jump are there within 0.2 s.
- `cargo run --release -p thrust-render --example traced_landing` makes the same flight with ray tracing and a pool of 1024, with zero validation messages. A moved origin changes the picture by less than 0.2 of 255 more than two frames without one. With `--measure` and 1280 patches a frame takes 2.2 to 5.2 ms on the same card, up to 0.8 ms of it for sliding patches while landing.
- `cargo run --release -p thrust-render --example space_flight` is a free flight through the solar system at true size, with landing and walking on Mercury, Venus, Earth, the Moon and Mars. The scene keeps +Y as up, so the program turns the whole space when the ship comes below 40 km more than 0.03 radians from the top of the globe. With `--check` it lands on all five and stands on the ground, `--part=0` to `--part=3` split that.
