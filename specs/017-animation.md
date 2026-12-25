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

## Acceptance
- A pose on the GPU matches the same pose computed on the CPU.
- 100 moving actors within a measured budget (`cargo run --release -p thrust-render --example actors`).
- No validation messages.
