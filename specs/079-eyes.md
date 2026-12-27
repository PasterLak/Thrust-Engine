# 079 Eyes

## Goal
Eyes that look wet and deep at portrait distance, in the same passes and rays as everything else, without an extra image.

## Design
- `Material::eye` turns a material into an eyeball. The mesh is one closed body with a cornea that bulges along local +Z, centred on the eyeball. `Eye::iris` is the radius of the iris, `Eye::depth` the distance of its plane from the centre, `Eye::pupil` the opening from 0 to 1 of the iris. All are in mesh units. `renderer.set_material` changes the pupil at run time.
- `albedo` and `normal` are atlases: the left half is the white seen from the front, the right half the iris as a disc with a pupil drawn at 0.3. `uv_scale` is one over the radius of the eyeball. Mesh coordinates are not used.
- `eye.slang` bends the view ray at the cornea with `ior` and meets the iris plane analytically, so the iris swims behind the glass and its fibres stretch with the pupil. The iris is lit with a concave normal, reflections use the clear cornea.
- The white scatters light with `scatter`, as skin does (013). Eight short rays per pixel darken it towards the lids, because the thin shadow of a lid is lost in screen-space light.
- Panel lamps are mirrored analytically in the cornea (`panelsSeen`), so a softbox gives a clean rectangle at any size. The mirrored lamps are 2.2 times brighter than the glass alone would show, as photographs have near white catchlights. The white shows them at 0.014 of that strength.
- The G-buffer kind is 32. The first normal is the one for soft light, the second the cornea.
- Lids are the task of the application: bones or morph targets have to keep them outside the cornea while the eye turns.

## Limits
- Eyes take no coat, sheen or brushing. The iris casts no caustics.
- OpenGL and Metal draw the plain material with the atlas as an ordinary texture. Give them another material.

## Acceptance
The demo ThrustFace draws both eyes at 1 m to 7 m without validation messages, with the iris inside the lids at every allowed angle.
