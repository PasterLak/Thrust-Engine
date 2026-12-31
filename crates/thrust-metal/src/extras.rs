#![allow(unsafe_code)]

use crate::backend::{Metal, Texture};
use crate::canvas::MetalCanvas;
use crate::context::{Gpu, MetalContext, SCREEN};
use crate::pass::{
    Encoder, Slot, Unit, bind_material, draw_part, draw_quads, fragment_bytes, fragment_texture, screen,
    vertex_bytes,
};
use crate::targets::{DEPTH, Image, PICTURE, PassPlan, Probe, RawTexture, Shadows, image, shadow_format};
use crate::transfer::{origin, size};
use objc2_metal::{
    MTLBlitCommandEncoder, MTLCommandEncoder, MTLRenderCommandEncoder, MTLScissorRect, MTLTexture,
};
use objc2_quartz_core::CAMetalDrawable;
use thrust_core::Result;
use thrust_core::bytemuck::{Pod, Zeroable};
use thrust_core::math::Mat4;
use thrust_raster::backend::{
    Backend, Filter, Frame, Paint, Part, Pixels, Step, Target, TextureLayout, overlap,
};
use thrust_raster::{Quad, Quality};

const SMALL: u32 = 4;
const SLICES: [usize; 6] = [0, 1, 3, 2, 4, 5];

pub(crate) struct Extras {
    pub lamps: Shadows,
    pub lamp_side: u32,
    probe: Option<Probe>,
    no_probe: RawTexture,
    no_mirror: RawTexture,
    no_depth: RawTexture,
    pub far: Shadows,
    pub far_side: u32,
    pub bytes: usize,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct LensData {
    matrix: Mat4,
    cascade: i32,
    padding: [i32; 3],
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct PaintData {
    rows: [[f32; 4]; 3],
    opacity: [f32; 4],
}

impl LensData {
    pub fn new(matrix: Mat4, cascade: i32) -> Self {
        Self {
            matrix,
            cascade,
            padding: [0; 3],
        }
    }
}

impl Extras {
    pub fn new(gpu: &Gpu, quality: &Quality) -> Result<Self> {
        let on = quality.lamp_shadows > 0;
        let lamp_side = if on { quality.lamp_shadow_side } else { SMALL };
        let count = quality.lamp_shadows.max(1);
        let lamps = Shadows::with(gpu, shadow_format(quality), lamp_side, count)?;
        let none = Image::flat([SMALL; 2]);
        let no_probe = image(gpu, &Image { cube: true, ..none })?;
        let side = quality.reflections;
        let probe = (side > 0).then(|| Probe::new(gpu, side, quality)).transpose()?;
        Ok(Self {
            bytes: lamps.bytes + probe.as_ref().map_or(0, |probe| probe.bytes),
            lamps,
            lamp_side,
            probe,
            no_probe,
            no_mirror: image(gpu, &none)?,
            no_depth: image(
                gpu,
                &Image {
                    format: DEPTH,
                    ..none
                },
            )?,
            far: Shadows::with(gpu, shadow_format(quality), SMALL, 1)?,
            far_side: SMALL,
        })
    }

    pub fn bind(&self, encoder: &Encoder, target: Target, mirror: Option<&RawTexture>) {
        let probe = match target {
            Target::Probe(_) => None,
            _ => self.probe.as_ref().map(|probe| &probe.map),
        };
        let mirror = mirror.filter(|_| target == Target::Scene);
        fragment_texture(encoder, Unit::Probe, probe.unwrap_or(&self.no_probe));
        fragment_texture(encoder, Unit::Mirror, mirror.unwrap_or(&self.no_mirror));
        fragment_texture(encoder, Unit::LampShadow, &self.lamps.map);
        fragment_texture(encoder, Unit::FarShade, &self.far.map);
        fragment_texture(encoder, Unit::Occlusion, &self.no_mirror);
    }

    pub fn nothing(&self) -> &RawTexture {
        &self.no_mirror
    }

    pub fn no_depth(&self) -> &RawTexture {
        &self.no_depth
    }

    pub fn grow_far(&mut self, far: Shadows) {
        self.bytes += far.bytes;
        self.far_side = far.side;
        self.far = far;
    }
}

impl Metal {
    pub(crate) fn plan_of(&self, target: Target) -> (&PassPlan, [u32; 2]) {
        let extras = &self.extras;
        match target {
            Target::Shadow(layer) => (&self.shadows.layers[layer], [self.shadows.side; 2]),
            Target::LampShadow(layer) => (&extras.lamps.layers[layer], [extras.lamp_side; 2]),
            Target::Mirror => (self.targets.mirror_scene(), self.targets.mirror_size()),
            Target::Probe(_) => match &extras.probe {
                Some(probe) => (&probe.scene, [probe.side; 2]),
                None => (&self.targets.scene, self.targets.inner),
            },
            Target::Film => match &self.targets.film {
                Some(film) => (&film.scene, film.size),
                None => (&self.targets.scene, self.targets.inner),
            },
            Target::Scene => (&self.targets.scene, self.targets.inner),
        }
    }

    pub(crate) fn aim_lens(&self, encoder: &Encoder, step: Step) {
        let (matrix, cascade) = match step {
            Step::Shadow(layer) => (Mat4::IDENTITY, layer as i32),
            _ => (self.lens, -1),
        };
        vertex_bytes(encoder, Slot::Lens, &LensData::new(matrix, cascade));
    }

    pub(crate) fn cut(&mut self, window: Option<[i32; 4]>) {
        let whole = [0, 0, self.area[0] as i32, self.area[1] as i32];
        let [x, y, width, height] = overlap(whole, window.unwrap_or(whole));
        self.hidden = width == 0 || height == 0;
        if let Some(encoder) = self.open.as_ref().filter(|_| !self.hidden) {
            encoder.setScissorRect(MTLScissorRect {
                x: x as usize,
                y: (whole[3] - y - height) as usize,
                width: width as usize,
                height: height as usize,
            });
        }
    }

    pub(crate) fn start_paint(&mut self, frame: &Frame<Self>, paint: &Paint) {
        let window = self
            .window
            .map_or(paint.window, |other| overlap(paint.window, other));
        self.cut(Some(window));
        let Some(encoder) = &self.open else { return };
        encoder.setRenderPipelineState(&self.pipelines.paint);
        let data = PaintData {
            rows: paint.rows,
            opacity: [paint.opacity, 0.0, 0.0, 0.0],
        };
        fragment_bytes(encoder, Slot::Paint, &data);
        bind_material(encoder, frame, Step::Paint, paint.material);
    }

    pub(crate) fn paint_part(&self, frame: &Frame<Self>, part: &Part, instance: u32) {
        if let Some(encoder) = self.open.as_ref().filter(|_| !self.hidden) {
            draw_part(encoder, frame, part, instance, 1);
        }
    }

    pub(crate) fn put_board(&self, picture: &Texture, place: Mat4, opacity: f32) {
        let Some(encoder) = self.open.as_ref().filter(|_| !self.hidden) else {
            return;
        };
        encoder.setRenderPipelineState(&self.pipelines.board);
        encoder.setDepthStencilState(Some(&self.shaders.behind_depth));
        vertex_bytes(encoder, Slot::Board, &place);
        fragment_bytes(encoder, Slot::Texel, &[opacity, 0.0, 0.0, 0.0]);
        fragment_texture(encoder, Unit::Source, &picture.raw);
        draw_quads(encoder, 1);
    }

    pub(crate) fn keep_face(&self, face: usize) {
        let Some(probe) = &self.extras.probe else { return };
        let Ok(copies) = self.recorder.borrow_mut().copies() else {
            return;
        };
        let side = probe.side as usize;
        unsafe {
            copies.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                &probe.face,
                0,
                0,
                origin(0, 0),
                size(side, side),
                &probe.map,
                SLICES[face],
                0,
                origin(0, 0),
            );
        }
        if probe.map.mipmapLevelCount() > 1 {
            copies.generateMipmapsForTexture(&probe.map);
        }
    }

    pub(crate) fn copy_film(&self, picture: &Texture, area: [u32; 2]) {
        let Some(film) = &self.targets.film else { return };
        let Ok(copies) = self.recorder.borrow_mut().copies() else {
            return;
        };
        let [width, height] = area.map(|side| side as usize);
        unsafe {
            copies.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                &film.picture,
                0,
                0,
                origin(0, 0),
                size(width, height),
                &picture.raw,
                0,
                0,
                origin(0, 0),
            );
        }
    }

    pub(crate) fn cover(&self, encoder: &Encoder) {
        if let Some(overlay) = &self.overlay {
            fragment_texture(encoder, Unit::Source, &overlay.raw);
            screen(encoder, &self.pipelines.overlay);
        }
    }

    pub(crate) fn cover_picture(&self) -> Result<()> {
        if self.overlay.is_some() {
            let encoder = self.encoder(&self.targets.cover)?;
            self.cover(&encoder);
            encoder.endEncoding();
        }
        Ok(())
    }

    pub(crate) fn make_canvas(&self, letters: usize, quads: usize) -> Result<MetalCanvas> {
        let context = MetalContext {
            gpu: self.gpu.clone(),
            surface: None,
        };
        let format = if self.surface.is_some() { SCREEN } else { PICTURE };
        MetalCanvas::on(context, format, letters, quads)
    }

    pub(crate) fn lay_canvas(&mut self, canvas: &mut MetalCanvas, quads: &[Quad]) -> Result<()> {
        if quads.is_empty() {
            return Ok(());
        }
        canvas.send_letters();
        let shown = self.surface.is_some();
        if shown && self.drawable.is_none() {
            self.finish()?;
        }
        let target = match &self.drawable {
            Some(drawable) => drawable.texture(),
            None if shown => return Ok(()),
            None => self.targets.finished().clone(),
        };
        let color = unsafe { self.targets.cover.colorAttachments().objectAtIndexedSubscript(0) };
        color.setTexture(Some(&target));
        let encoder = self.encoder(&self.targets.cover);
        color.setTexture(Some(&self.targets.picture));
        let encoder = encoder?;
        let drawn = canvas.draw_into(&encoder, self.targets.output, quads);
        encoder.endEncoding();
        if !shown {
            self.recorder.get_mut().submit(false);
        }
        drawn
    }

    pub(crate) fn keep_overlay(&mut self, picture: Option<([u32; 2], &[u8])>) -> Result<()> {
        let Some((size, pixels)) = picture else {
            self.overlay = None;
            return Ok(());
        };
        if let Some(texture) = self.overlay.as_ref().filter(|texture| texture.size == size) {
            let place = [0, 0, size[0] as usize, size[1] as usize];
            return self.write_texture(texture, 0, place, pixels);
        }
        let layout = TextureLayout::plain(Pixels::Rgba8, size, Filter::Smooth, Some(pixels));
        self.overlay = Some(self.texture(layout)?);
        Ok(())
    }
}
