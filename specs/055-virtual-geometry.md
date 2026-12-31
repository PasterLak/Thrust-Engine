# 055 Virtual geometry

## Goal
Models of any size in a fixed amount of memory: a scan or sculpture of many millions of triangles is shown with as much detail as the picture can show, for rays and for raster renderers alike.

## Cutting
`carve(mesh)` in `thrust-asset` makes a file once, on all processor cores:
1. The mesh is cut into patches of about 2048 triangles.
2. Four patches that touch form a group, also over the border of two materials. The group is simplified to half of its triangles as one piece. Points that it shares with other groups do not move.
3. The result is cut into patches again, and the next level starts with them, until one small patch is left.

A group keeps a sphere and an error in metres, both never smaller than those of the groups it was made from. So any limit on the error gives a closed surface: at a border between two levels both sides still have the same points. Positions are rounded to one part in 262144 of the size of the model, before cutting and for all patches alike.

Normals are renewed for every level from the triangles of that level, or coarse triangles would be lit by the finest bumps. Corners that had different normals at one place stay sharp.

`carve_parts` takes a mesh for each material. A patch has one material, `CarvedPatch::material`, the number of its part. Parts that meet at equal points stay joined at every level.

`Carving::open` reads only the table of groups and patches, 48 and 20 bytes each. `Carving::read` reads the patches of one group.

## Choice
`Detail` in `thrust-scene` holds many models. `follow(view, host)` runs once a frame:
- It starts at the coarsest patches and refines the group with the largest error on the screen first, until all errors are below `DetailDesc::pixels` or three quarters of `DetailDesc::triangles` are planned. Too little memory makes the picture coarser, it never fails.
- What lies outside of the view counts a fifth. It stays coarser, but shadows and reflections still see it.
- Missing groups are read by threads, the largest error first. Groups that are not wanted stay until their place is needed, those unseen for longest go first.
- A group replaces the coarser patches in the frame in which all its patches are ready, so there is neither a hole nor a surface twice.

Objects added with the same `Arc<Carving>` are copies. Patches are read, uploaded and counted once for all of them, each copy chooses its own detail by its distance.

`DetailHost` is the renderer: `prepare` uploads a patch and returns nothing when the upload limit of the frame is used up, `show` adds an instance of it for an object and `hide` takes it away, `release` frees it. A patch is an ordinary mesh added while the scene runs, with its own structure for rays, so shadows, reflections and the path tracer use the same triangles as the picture.

## Limits
- No deforming models: every patch would need its weights, a pose and a refitted structure in each frame.
- Three materials that meet in one point hold this point at every level.
- The coarsest patches of all models are always in memory.
- A change of detail is not blended. Below an error of one pixel it is hard to see.
- Not available on the web, which has no library for meshes.

## Measured
RTX 3060 Ti and i7-12700K, 1280x720, example `stones`: 232 different stones with 1 002 240 000 triangles, 13 GB on disk, about 2.4 s to cut each when six are cut at once. With at most 4 million triangles in memory (374 MB with their structures) a flight between them takes 5.3 ms a frame, 7.5 ms in 99 % and 11.8 ms at most. `follow` with the host takes 0.7 ms, 2.0 ms at most. About 900 patches with 1.5 million triangles are shown. The camera flies fast, so in most frames some group was still on its way.

OpenGL, example `detail` with 3 million triangles in memory: 3.2 ms a frame with other programs running beside it. `follow` takes 7 ms there, most of it for the upload of patches.

## Acceptance
- Test of `thrust-asset`: every cut through the detail of a closed model is closed, from the coarsest to the finest.
- The same with three materials.
- Test of `thrust-scene`: two copies take exactly the memory of one, nine at different distances less than a tenth more, each without a hole.
- Test of `thrust-scene`: a flight of 600 frames with a host that is busy now and then never uncovers a part and stays within the limit.
- `cargo run --release -p thrust-render --example stones` fails when memory grows. `--stones=48` cuts fewer, `--measure` flies only. `cargo run --release -p thrust-gl --example detail -- --stones 48` shows the same stones with OpenGL.
