# 034 Strategy worlds

What a game needs that shows thousands of painted models on a large blended map.

- `MaterialFlags` has 64 bits. The lower half describes surfaces of any scene, the upper half the finishes below. Pipelines are compiled for the flags of the loaded scene only (`MaterialFlags::needs`).
- `PAINTED` materials carry colour, roughness and metal in the vertex. The tint of an instance colours the painted share, `Material::color` scales that tint, `verge` is the share of the snow cover it takes. `uv_scale` below 1 is the saturation. With `WEATHERED` dirt gathers at the foot of the model and grain and streaks break up the colour. With `RUSTED` the alpha of the tint is the share of rust, spread by noise.
- `GILDED` on a painted material adds light of its own: colour times `Material::emissive`, measured against the exposure, so 1 stays as bright by day and by night. The surface still takes sun and shade.
- `SHEER` on a painted material makes the alpha of the tint its opacity where it is seen through the surface of the sea. What lies behind is estimated from the depth of the water as a sandy floor: a second ray cost 0.1 ms on every frame, even without water. Above the water the surface is solid.
- `LAYERED` ground blends eight layers. `layers` packs their weights into the vertex, six bits each. `Material::base` names the first of eight materials: colour texture with a height in alpha (`cutout`), `uv_scale`, `verge` (how far the height decides), `emissive` (strength of the fine normals), `RELIEF` (projected from three sides). The ground material itself has the fine normal map, a broad tone in `height` and the wet band above the sea in `verge`.
- `Renderer::recolor` changes the colour of a material. `tint`, `hide` and `replace` change a still instance: at most 2048 records are copied per frame, the rest waits.
- `Crowd::trim` names the members in use, counted from the first. The rest is not sent, animated or built into the structure of the scene, so a pool of moving parts belongs at the end of the crowd and gives out its lowest free members first.
- `Renderer::set_shroud` lays a grid of visibility over the world. The last pass darkens the picture by it, so exposure and denoising do not see it. `shade` compares rows and sends only the changed ones.
- `Material::color` of the `SEA` material scales the colour of the water body, white keeps the ocean.
- `Environment::sun` and `moon` replace the directions that follow from the hour.
- `set_ruts` creates one picture over the whole map for the tracks of many vehicles. `Ruts::press` stamps oriented rectangles into it, `Ruts::fade` lets the two channels, snow and loose ground, fade. Layered ground reads it as depth.
