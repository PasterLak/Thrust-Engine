#![allow(unsafe_code)]

use crate::backend::{Buffer, Metal, Texture};
use crate::context::Gpu;
use crate::pass::{
    Encoder, Slot, Unit, bind_material, draw_part, draw_quads, fragment_bytes, fragment_texture, screen,
    vertex_bytes,
};
use crate::targets::{Image, PassPlan, Probe, RawTexture, Shadows, image, shadow_format};
use crate::transfer::{origin, size};
use objc2_metal::{
    MTLBlitCommandEncoder, MTLCommandEncoder, MTLRenderCommandEncoder, MTLScissorRect, MTLTexture,
};
use thrust_core::Result;
use thrust_core::bytemuck::{Pod, Zeroable};
use thrust_core::math::Mat4;
use thrust_raster::Quality;
use thrust_raster::backend::{Backend, Filter, Frame, Paint, Part, Pixels, Step, Target, TextureLayout};

const SMALL: u32 = 4;
const SLICES: [usize; 6] = [0, 1, 3, 2, 4, 5];

pub(crate) struct Extras {
    pub lamps: Shadows,
    pub lamp_side: u32,
    probe: Option<Probe>,
    no_probe: RawTexture,
    no_mirror: RawTexture,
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

fn overlap(one: [i32; 4], other: [i32; 4]) -> [i32; 4] {
    let start = [0, 1].map(|axis| one[axis].max(other[axis]));
    let end = [0, 1].map(|axis| (one[axis] + one[axis + 2]).min(other[axis] + other[axis + 2]));
    let [width, height] = [0, 1].map(|axis| (end[axis] - start[axis]).max(0));
    [start[0], start[1], width, height]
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
    }
}

impl Metal {
    pub(crate) fn plan_of(&self, target: Target) -> (&PassPlan, [u32; 2]) {
        let extras = &self.extras;
        match target {
            Target::Shadow(layer) => (&self.shadows.layers[layer], [self.shadows.side; 2]),
            Target::LampShadow(layer) => (&extras.lamps.layers[layer], [extras.lamp_side; 2]),
            Target::Mirror => (self.targets.mirror_scene(), self.targets.mirror_size()),
            Target::Probe(_) | Target::Scene => {
                match extras.probe.as_ref().filter(|_| target != Target::Scene) {
                    Some(probe) => (&probe.scene, [probe.side; 2]),
                    None => (&self.targets.scene, self.targets.inner),
                }
            }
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

    pub(crate) fn throw_specks(&self, specks: &Buffer, kinds: &Buffer, count: u32) {
        let Some(encoder) = self.open.as_ref().filter(|_| !self.hidden && count > 0) else {
            return;
        };
        encoder.setRenderPipelineState(&self.pipelines.speck);
        for (slot, buffer) in [(Slot::Specks, specks), (Slot::Kinds, kinds)] {
            unsafe { encoder.setVertexBuffer_offset_atIndex(Some(&buffer.raw), 0, slot as usize) };
        }
        draw_quads(encoder, count);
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
