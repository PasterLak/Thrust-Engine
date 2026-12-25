# 054 Virtual textures

## Goal
Very large textures in a small, fixed amount of video memory: only the parts that the picture shows, at the detail that it shows, are resident. `008-assets.md` streams whole levels of a texture, which still needs all of a level for a view of one corner.

## Use
`SceneDesc::page_megabytes` is the memory for pages. 0 is the default and changes nothing. Otherwise textures with a side of 4096 to 32768 and a short side of at least 512 come in pages. Cut out textures, screens and all smaller textures stay with the levels of `008`. A card without sparse textures treats all of them as before, `Gpu::page_cell` tells.

## Files
`open_pages` in `thrust-asset` cooks a texture once into pages of 64 KB: 512x256 texels for formats of 8 bytes a block, 256x256 for 16 bytes, the standard shape of Vulkan. Levels up to 512 texels follow in one piece. Packs hold pages without compression, because they are read one at a time.

## Memory
- `Gpu::create_paged_images` makes images without memory for their large levels. One allocation holds the levels up to 512 of all of them, always resident, and the pool of pages. All formats share the pool.
- `Gpu::bind_pages` moves pages between places. It runs on the queue of the frame, and the frame waits for it with a semaphore.
- A page that is taken away first leaves the table of the shader. Its memory gets a new owner two frames later, when no frame in flight reads it.

## Shader
Sampling stays one hardware fetch with its filters. Before it, a table gives the finest resident level at the four corners of the area that the filter can touch, and the wanted level is raised to it. So a filter never touches a missing page. The code depends on `FINISH_PAGED` and does not exist in pipelines of scenes without pages.

Each pixel notes at most one page that it wants, at its centre or at one of these corners, in one of 16384 places. The processor reads them two frames later, asks three threads for missing pages, coarse ones first, and takes away what was not seen for 60 frames, in need for 4.

## Too little memory
When all pages in the pool are in use, the wish of the whole scene gets coarser by half a level every 30 frames, up to 5 levels, and finer again when less than a third is in use. The picture loses detail, the memory stays.

## Limits
- Up to 48 pages, 3 MB, are bound and copied in a frame.
- The list of textures is fixed when the scene is loaded: materials added later use whole levels.
- The cooked cache and a pack hold a paged texture twice, whole and in pages.
- Raster renderers on OpenGL and Metal have no pages.

## Measured
RTX 3060 Ti and i7-12700K, 1280x720, example `pages`: nine textures of 8192, 383 MB, with a pool of 32 MB. Four views use up to 16 MB of it. A drive over all of them takes 0.22 ms of processor time a frame, 2.2 ms at most, and pages cost 0.01 ms of the graphics card. Textures of 4096 in pages differ from whole ones by 0.38 of 255 at most, in 13 MB instead of 75 MB.

## Acceptance
- Tests of `thrust-asset`: every page has its place and one above, a page holds its part of a level, pages from a pack equal those from the folder.
- `cargo run --release -p thrust-render --example pages` compares pages with whole textures in four views and fails above 0.8 of 255. It also drives with 32 and 4 MB and fails when memory grows. `--measure` stops after the first drive, `--validation` checks Vulkan.
