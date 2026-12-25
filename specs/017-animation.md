# 017 Animation

## Goal
Characters with skeletons and morph targets. Poses are computed headless on the CPU, vertices are deformed on the GPU.

## Import
- `thrust_asset::load_rig` reads a glTF or GLB file with skins, morph targets and animations. The cooked form is one self-contained GLB without pictures, so packs need no source files.
- Every node of the file becomes a `Joint`, parents first. A `Bind` ties a joint to its inverse bind matrix. Parts without a skin follow their own node with one bind, so rigid moving parts need no special case.
- A vertex follows up to 4 binds (`Influence`, 16 bytes). Further sets (`JOINTS_1`) are ignored. Weights are normalized.
- A morph target stores 16 bytes per vertex: a position and a packed normal difference.
- Textures inside a GLB are not read. Materials refer to files.

## Poses
`thrust-animation` depends on no renderer. `Pose` holds the local transform of each joint and the morph weights.
- `sample` writes a clip at a time into a pose, joints without a track keep their value. Step, linear and cubic keys are supported.
- `blend` moves a pose towards another one. `Pose::matrices` writes one matrix per bind.
- Nothing allocates after a pose is created. The same input gives the same result on every machine with the same float unit settings.

## Playing
- `Player` runs states. A state plays one clip, a line of clips by one value (speed) or a plane by two (direction), all in the same phase, at most 16 clips. A change of state keeps the offset and the speed of the old pose and lets them fade, so only the new state is sampled and a change may interrupt another. The project decides when to change.
- `Player::advance` returns the movement of the root joint for the actor and takes it out of the pose. It calls back for each `Cue` it passes, such as a footstep.
- `Mask` gives each joint a share: `blend_masked` for a layer such as an upper body, `add` for the difference between two poses.
- `Retarget` carries a pose to another skeleton by the turn from the rest pose. Both rest poses must have the same stance.

## Inverse kinematics
All places are in the space of the actor. Each solver places the joints it needs and works on top of any pose, with a weight.
- `Pose::reach` bends a `Limb` of two bones to a `Goal`, exact, with a direction for the knee or elbow and an easing before full length, so it does not snap straight.
- `Pose::curl` bends a `Chain` of any length by cyclic descent, with a `Limit` for each joint: a cone with swing and twist, or a hinge with its two end angles. It starts from the pose it is given, so a chain that follows a goal moves smoothly.
- `Pose::look` spreads a turn over spine, neck and head with a greatest angle.
- `Pose::stand` puts feet on the ground that a callback reports, tilts them with it and lowers the hips to the lower foot. Heights are smoothed over time.
- `Pose::sway` moves spring bones such as hair, tails and straps, keeps their length and keeps them out of `Bumper` capsules. Fixed small steps give the same hang at any frame rate.

## Ragdolls
- `RigidBodies::add_ragdoll` in `thrust-physics` joins a capsule for each `Bone` with limits of swing and twist. It is parked and free until `fall` starts it with the places and speeds of the last two poses. Slow limp bodies are braked, so it comes to rest.
- `flex` gives it muscles that pull to a pose. With the hips held it takes a blow and comes back, with fading strength it falls like a living body. 900 is a tense body, 200 a weak one.
- `Doll` does the same in rapier sets that belong to the game (`Sets`), with `brake` before each step. `states` and `restore` keep a fall for a save or a rewind.
- `shown` gives the places for `Pose::put`, `Player::resume` gets up from there.

Measured on an i7-12700K for a person of 13 joints: player with two clips 0.5 us, feet 1.2 us, gaze and arm 0.7 us (`cost_of_a_person`).

## Rendering
- `SceneDesc::skins` names a mesh and gives influences and morph targets per part. Each instance of such a mesh becomes an actor with its own deformed vertices, geometry records and acceleration structure. Rest vertices, influences, morphs and indices are shared.
- `Renderer::actor(instance)` returns the matrices and morph weights to fill. The instance itself moves by `Motion::Guided`.
- The GPU blends in one pass, keeps the last positions for motion vectors, and refits the structures. One changed actor per frame is rebuilt instead, in turn, so quality does not decay.
- An actor whose pose did not change costs nothing: no upload, no dispatch, no refit.
- Actors are always traced, never drawn by the raster path. Their reach is 3 times the radius of the rest pose.

Measured on an RTX 3060 Ti at 1280x720, 100 actors with 24 bones and 6144 triangles each: 0.91 ms of GPU time (deform 0.07, refit 0.55, rebuild 0.30) and 0.9 ms of CPU time while all move, nothing while all rest.

## Limits
- Normals use the blended matrix, which is exact only without uneven scaling.
- No level of detail and no shared poses for crowds yet.
- Clips are not compressed.

## Acceptance
- A pose on the GPU matches the same pose computed on the CPU.
- 100 moving actors within a measured budget (`cargo run --release -p thrust-render --example actors`).
- A walk on steps, a reaching arm, a blow, a fall and getting up look right (`cargo run --release -p thrust-render --example people`).
- No validation messages.
