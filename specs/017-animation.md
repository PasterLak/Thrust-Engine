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
- `Player` runs states. A state plays one clip, a line of clips by one value (speed) or a plane by two (direction), all in the same phase, at most 16 clips. A change of state keeps the offset and the speed of the old pose and lets them fade, so only the new state is sampled and a change may interrupt another. The project decides when to change, by itself or with a graph.
- `Motion::Gaits` mixes walks, runs and side steps by the wanted velocity in the space of the actor (`Player::aim`, x to its left, y ahead). `Player::measure` reads speed, length of a cycle and the time each foot stands from the clips, with or without a moving root. Clips are then lined up by the middle of a step, and the pace follows the asked speed exactly, between 0.45 and 1.6 of the natural one. A clip that stands still may be one of them.
- `Player::planted` says how much each foot stands. `Pose::grip` keeps a standing foot where it landed in the world and lets go softly when it lifts or is more than `Grip::farthest` away. Call it after `advance` and before `stand`, and `Grip::shift` when the origin moves.
- `Player::advance` returns the movement of the root joint for the actor and takes it out of the pose. It calls back for each `Cue` it passes, such as a footstep.
- `Mask` gives each joint a share: `blend_masked` for a layer such as an upper body, `add` for the difference between two poses.
- `Retarget` carries a pose to another skeleton by the turn from the rest pose. Both rest poses must have the same stance.

## Graph
- `Graph` holds rules and is shared by all characters of a kind. A `Rule` leads from one state, or from any other one, to a state when all its conditions hold: a value above or below a limit, a call, a share of the clip that has passed, its end, or `When::Passing`. The first rule that holds is taken, so rules for hits and falls stand first.
- `Course` is the small part of each character: its values (`set`), its calls (`call`) and what it waits for. `Course::follow` runs before `Player::advance`. A call is used by one rule, or forgotten after `Graph::patience`, so a press a moment too early still counts.
- Rules that name missing states or values, or have no condition, are refused by `Graph::new`.
- Gaits begin and pass at the middle of a step, where the feet are side by side. `When::Passing` waits for it, so a character stops with its feet together. A foot in the air when the state changes counts as standing only after most of the fade. With both and `Pose::grip`, feet slide 8 mm on 15 m of starts, turns, changes of speed and stops.

## Motion matching
For recordings instead of hand-made states: the engine picks the moment of the recordings that fits best.
- `Library::new` reads clips (`Shot`, looped or not) 30 times a second: the path and the facing at 0.33, 0.67 and 1 s ahead (`GLANCES`), places and speeds of the feet, speed of the hips. Each group is divided by its spread and multiplied by its share in `Weights`.
- `Matcher::advance` takes the wanted `Way` in the space of the actor. Ten times a second, and at once when the wish changes suddenly, it looks for the nearest moment, and changes with the fade of `Player` only when that beats the clip it plays by 8 %. `Way::toward` makes a way from the speed now, the wanted speed and the wanted facing.
- `Matcher::planted` goes to `Pose::grip`.
- 128 bytes for each moment and 14.5 us for a search in 5.3 minutes of recordings (9627 moments, i7-12700K). Boxes around 16 moments skip most of them.
- The library holds no pose, clips stay where they are and may be packed. A recording should hold starts, stops and turns. Without them the matcher still changes, but the fade has to hide it.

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
- The GPU blends in one pass, keeps the last positions for motion vectors, and refits the structures. Changed actors are rebuilt instead in turn, so quality does not decay: at most one a frame, and on average 12 000 triangles a frame, so a body of 96 000 triangles is built every eighth. That saves 0.3 to 0.4 ms a frame in ThrustVillage.
- An actor whose pose did not change costs nothing: no upload, no dispatch, no refit.
- Actors are always traced, never drawn by the raster path. Their reach is 3 times the radius of the rest pose.

Measured on an RTX 3060 Ti at 1280x720, 100 actors with 24 bones and 6144 triangles each: 0.91 ms of GPU time (deform 0.07, refit 0.55, rebuild 0.30) and 0.9 ms of CPU time while all move, nothing while all rest.

## Compressed clips
`PackedClip::new` packs a clip for a skeleton and a `Shell`, the boxes of skin around each joint, within an error limit in metres at the skin.
- Each track is resampled at even steps with the fewest keys that keep the limit, so sampling finds its keys without a search. A joint gets the share of the limit that its depth allows, parents first, and its error counts for everything that hangs on it.
- A rotation takes 48 bits, places and scales take 16 bits for each axis within the range of the track, a still track one value.
- `PackedClip::error` is the greatest distance between the skin of both clips at 120 moments per second and at every key. A clip that jumps cannot keep a small limit and is refused.
- `Player`, `Pose::sample` and `Troupe` take both kinds of clip (`Footage`).

## Crowds
`Troupe` decides who wears which body, `guises` in the renderers are the bodies. The program owns places and acts, the troupe owns poses. Neither knows the other.
- A guise is a slot with its own matrices, deformed vertices and acceleration structure. Any number of characters wear one. `SceneDesc::guises` gives the count for each skinned mesh, `Renderer::guise(slot, fresh)` its matrices, `Crowd::wear(member, slot, ..)` puts it on a member of `SceneDesc::crowd`. Only guises that got a new pose are sent, deformed and refitted.
- An `Act` is a looped clip with a speed. All poses of an act run on `TroupeDesc::phases` even phases of one clock. A character keeps its phase, near or far, so a change between its own pose and the shared one shows the same moment.
- The first `Grade` holds own poses for the nearest characters in view, at most `TroupeDesc::own`. A callback may change such a pose (gaze, feet on the ground). The change fades in and out over `TroupeDesc::fade`, and the guise is given back only when nothing of it is left.
- Every further grade has one guise for each act and phase, a coarser mesh with fewer bones (`thrust_asset::reduce_rig`), and `every`, the frames between two poses. Guises nobody wears cost nothing.
- A change of act takes an own pose for the length of the fade. Without a free one it waits up to one fade, then cuts.
- Characters out of view keep a shared pose for shadows and reflections up to `TroupeDesc::unseen`, beyond it they are not drawn.
- A grade begins where its error is below a pixel: distance = error / (field of view / rows of pixels).
- In the example the change of grade at 12, 28 and 80 m alters fewer pixels of a body than one frame of walking does, or as many.
- All memory is taken when the troupe and the scene are made. Limits: members, own poses, phases x acts for each further grade.

Example `crowds`, a mannequin of 17 bones and 36 184 triangles, 32 own poses, 24 phases, 3 acts, grades with 36 184, 2076, 910 and 445 triangles up to 12, 28, 80 and 260 m. RTX 3060 Ti and i7-12700K, 1280x720, medians of 180 frames. No heap allocation in them.

| `thrust-render` | Animation CPU | Renderer CPU | GPU | Skin, refit and rebuild | Memory |
|---|---:|---:|---:|---:|---:|
| Empty | - | - | - | - | 365 MB |
| 1000, each an actor of its own | 0.76 ms | 2.10 ms | 47.35 ms | 42.4 ms | 4815 MB |
| 1000 in a troupe | 0.10 ms | 0.33 ms | 6.14 ms | 1.8 ms | 719 MB |
| 5000 in a troupe | 0.21 ms | 0.43 ms | 6.29 ms | 1.9 ms | 719 MB |

With OpenGL the processor waits for the graphics card in these frames, so only the time on the card says something: 25.3 ms for 1000 actors of their own, 2.4 ms in a troupe, 3.8 ms for 5000, 82 MB in all.

Three clips of the mannequin shrink from 39 564 to 6744 bytes with 1.5 mm of error at the skin, to 3138 bytes with 28 mm for the last grade. For 13 joints a sample takes 0.41 us instead of 0.45 us (`cost_of_a_sample`).

## Limits
- Normals use the blended matrix, which is exact only without uneven scaling.
- Crowds: acts loop, falls and other single moves need an own pose from the callback or an instance of its own. The raster renderers ignore the tint of a member.

## Acceptance
- Standing feet slip less than 3 % of the speed at every speed from 1 to 4.2 m/s, and less than 2 % when four directions are mixed (tests of `thrust-character` and `thrust-animation`).
- A pose on the GPU matches the same pose computed on the CPU.
- 100 moving actors within a measured budget (`cargo run --release -p thrust-render --example actors`).
- A walk on steps, a reaching arm, a blow, a fall and getting up look right (`cargo run --release -p thrust-render --example people`).
- A crowd of 1000 and 5000 within a measured budget, no jump between own and shared poses (`cargo run --release -p thrust-character --example crowds`).
- No validation messages.
