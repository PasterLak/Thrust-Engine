# 043 Rooms

## Goal
Closed, dark rooms at night, lit by lamps, candles, fire and a torch in the hand. There is no sun, no weather and no terrain. Used by Lightmare.

## Design
- `Renderer::for_interior` creates the renderer in this mode, `set_interior` changes its values every frame and does nothing in other renderers. The mode is the pipeline constant `INTERIOR` (id 5) on top of `STUDIO`, so other projects pay nothing for it.
- Rooms have their own entry shaders `interior_*.slang` for the surfaces, the light and the picture. They exist only in this mode, while the shaders of the open world are not compiled. Lamps, reuse of light samples, decals, cloth, varnish, upscaling and the picture effects are shared with the other modes.
- `Interior` holds the flat sky behind the windows, ambient light, exposure, haze, vignette, grain, saturation, bloom, warm dust in a menu, ground fog, hot air above a fire and floating specks. `beam` names the lamp that is the torch: its cone is drawn sharply and is not part of the resampled light.
- A lamp that jumps in brightness shortens the memory of the light samples to 5 frames, so a switched lamp does not leave a ghost. The torch does not count.
- Rooms know point and spot lamps with cookies. Panels, shining meshes and light profiles belong to the open world. There is no sky map and no rain shelter to compute.
- `hold` puts a guided instance in front of everything and out of all shadows.

## Finishes
Material flags of rooms: `LACQUER` wood, `TILES`, `PUDDLES`, `VARNISH` on polished floors, `FABRIC`, `THIN` cloth that lets light through, `FILM` for a television, `FLAME` for a burning card, `PANE` for thin glass without a body. `verge` holds the opacity of a pane, the seconds of a film and the height of puddles and stains. Patterns stay fixed in the world when the origin shifts.
- `AGED` lays stains, cracks, streaks, loose wallpaper above 1.12 m, dust and fine grit over the shell of a room (`ageing.slang`). Loose wallpaper is rare, and facing walls differ. It expects the floor at height 0 and walls of 3 m.
- `WEB` together with `PANE` draws a cobweb. The texture coordinates are metres from its hub, plus 10 times its number in u, which varies the pattern. A single thread is a strip with metres along it in u and 10 plus metres across it in v.
- Highlights of lamps ask with a ray whether a wall stands between, so lacquer never mirrors the moon or a fire of another room. Sparks and hot air compare distances along the ray with a slack of 12 cm for the flames before them.
- With a moon the picture gets deeper shadows (`deepenShadows` in `grade.slang`), highlights keep their level.
- `RELIEF` uses `Material::height`, white is the surface and black lies `Interior::relief` metres below.
- `Interior::adaptation` is the range by which the eye changes the exposure, quickly down and slowly up. Equal values turn it off.

## Direct light
`Lighting::Direct` draws rooms with clusters and without rays. It is a plain classic picture: no finishes, no reflections, panes and flames are dithered.
- `Shadows::Mapped` gives every lamp shadow tiles in one atlas of 4096 x 8192: 20 large and 48 small ones. A narrow cone takes one tile, other lamps up to six. Near lamps and cones get large tiles.
- A tile is drawn again only when its lamp or a caster near it moves. Lamps without a free tile shine without shadow.
- Only faces turned away from the lamp are drawn, so lit faces never shade themselves. Casters within the `clearance` of a lamp are cut off.
- Only the first 256 lamps of a scene can cast shadows, panels never do. Mesh shaders are required, otherwise the picture is traced.

- `Gpu::without_rays` opens a card without its ray tracing, and cards that have none are accepted. Then shaders with ray queries are not compiled, no ray structures are built, and traced light answers with an error. `Gpu::caps().rays` tells it.

## Acceptance
- A still room draws no shadow tiles, a moving door draws only the tiles that see it.
- Other modes keep their picture and their time.
- Unit tests cover the plan of the tiles, the noticed moves and the memory of lamps.
