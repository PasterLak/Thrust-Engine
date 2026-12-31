use crate::backend::OpenGl;
use crate::canvas::GlCanvas;
use crate::device::{Attribute, Block, Buffer, Device, Format, Program, Target, Unit};
use crate::targets::{Mirror, Shadows};
use crate::texture::Texture;
use thrust_core::math::Mat4;
use thrust_core::{HostLayer, Result};
use thrust_raster::backend::{
    Batch, FAR_SHADE_SIDE, Filter, Frame, GroundVertex, INFLUENCE, KindData, Paint, Part, Pixels,
    ShownSplats, Speck, Step, TextureLayout, VERTEX, overlap,
};
use thrust_raster::{Quad, Quality};

const SMALL: u32 = 4;

pub(crate) struct Extras {
    pub lamps: Shadows,
    pub lamp_side: u32,
    pub probe: Texture,
    pub probe_side: u32,
    pub probe_target: Option<Target>,
    pub nothing: Texture,
    pub far: Shadows,
    pub far_side: u32,
}

impl Extras {
    pub fn new(device: &Device, quality: &Quality) -> Result<Self> {
        let on = quality.lamp_shadows > 0;
        let lamp_side = if on { quality.lamp_shadow_side } else { SMALL };
        let probe_side = quality.reflections.max(SMALL);
        let probe = device.cube(probe_side, probe_side.ilog2() - 1)?;
        let probe_target = if quality.reflections > 0 {
            Some(device.probe_target(&probe, probe_side)?)
        } else {
            None
        };
        Ok(Self {
            lamps: Shadows::with(device, Pixels::Depth16, lamp_side, quality.lamp_shadows.max(1))?,
            lamp_side,
            probe,
            probe_side,
            probe_target,
            nothing: device.cube(SMALL, 1)?,
            far: Shadows::with(device, Pixels::Depth16, SMALL, 1)?,
            far_side: SMALL,
        })
    }

    pub fn bytes(&self) -> usize {
        let depth = self.probe_target.as_ref().map_or(0, |target| target.bytes);
        self.lamps.map.bytes + self.far.map.bytes + self.probe.bytes + depth
    }

    pub fn delete(self, device: &Device) {
        self.lamps.delete(device);
        self.far.delete(device);
        if let Some(target) = self.probe_target {
            device.delete_target(target);
        }
        device.delete_texture(self.probe);
        device.delete_texture(self.nothing);
    }
}

impl OpenGl {
    pub(crate) fn start_paint(&self, frame: &Frame<Self>, paint: &Paint) {
        let device = &self.device;
        let program = &self.programs.paint;
        device.use_program(program);
        device.set_paint(program, paint.rows, paint.opacity);
        device.scissor(Some(
            self.window
                .map_or(paint.window, |other| overlap(paint.window, other)),
        ));
        let (surfaces, offset, size) = frame.surface(paint.material);
        device.bind_block(Block::Surface, surfaces, offset, size);
        let [albedo, arm, normal] = frame.textures(paint.material);
        device.bind_texture(Unit::Albedo, albedo);
        device.bind_texture(Unit::Arm, arm);
        device.bind_texture(Unit::Normal, normal);
    }

    pub(crate) fn paint_part(&self, frame: &Frame<Self>, part: &Part, instance: u32) {
        let device = &self.device;
        self.bind_corners(frame, part, true);
        device.without_attributes(3..4);
        device.set_instance(3, instance);
        let start = part.first_index as usize * thrust_raster::backend::INDEX;
        device.draw_indexed(part.indices, start, part.wide, 1);
    }

    pub(crate) fn bind_corners(&self, frame: &Frame<Self>, part: &Part, normals: bool) {
        let device = &self.device;
        let start = part.first_vertex as usize * VERTEX;
        let vertex = |slot, count, format, offset| Attribute {
            slot,
            count,
            format,
            stride: VERTEX as i32,
            offset: start + offset,
            per_instance: false,
        };
        device.attribute(frame.vertices(), &vertex(0, 3, Format::Float, 0));
        if normals {
            device.attribute(frame.vertices(), &vertex(1, 2, Format::SignedUnit16, 12));
        }
        device.attribute(frame.vertices(), &vertex(2, 2, Format::Float, 16));
    }

    pub(crate) fn make_canvas(&self, letters: usize, quads: usize) -> Result<GlCanvas> {
        let canvas = GlCanvas::on(self.device.beside()?, letters, quads);
        self.device.take_over();
        canvas
    }

    pub(crate) fn lay_canvas(&mut self, canvas: &mut GlCanvas, quads: &[Quad]) -> Result<()> {
        if quads.is_empty() {
            return Ok(());
        }
        let target = (!self.device.has_window()).then(|| self.targets.finished());
        self.device.begin(target, self.targets.output, false, false);
        let drawn = canvas.draw(self.targets.output, quads);
        self.device.blend(false);
        self.device.take_over();
        drawn
    }

    pub(crate) fn put_overlay(&mut self, picture: Option<([u32; 2], &[u8])>) -> Result<()> {
        let Some((size, pixels)) = picture else {
            if let Some(old) = self.overlay.take() {
                self.device.delete_texture(old);
            }
            return Ok(());
        };
        if let Some(texture) = self.overlay.as_ref().filter(|texture| texture.size == size) {
            let place = [0, 0, size[0] as usize, size[1] as usize];
            return self.device.write_texture(texture, 0, place, pixels);
        }
        let layout = TextureLayout::plain(Pixels::Rgba8, size, Filter::Smooth, Some(pixels));
        let texture = self.device.texture(layout)?;
        if let Some(old) = self.overlay.replace(texture) {
            self.device.delete_texture(old);
        }
        Ok(())
    }

    pub(crate) fn throw_specks(
        &self,
        program: &Program,
        specks: &Buffer,
        kinds: &Buffer,
        corners: i32,
        count: u32,
    ) {
        let device = &self.device;
        device.use_program(program);
        device.bind_block(Block::Kinds, kinds, 0, size_of::<KindData>());
        for slot in 0..4 {
            let attribute = Attribute {
                slot,
                count: 4,
                format: Format::Float,
                stride: size_of::<Speck>() as i32,
                offset: slot as usize * 16,
                per_instance: true,
            };
            device.attribute(specks, &attribute);
        }
        device.draw_strips(corners, count);
        device.without_attributes(0..6);
    }

    pub(crate) fn prepare_film(&mut self, size: [u32; 2]) -> Result<()> {
        if self.targets.film.as_ref().is_some_and(|film| film.size == size) {
            return Ok(());
        }
        if let Some(old) = self.targets.film.take() {
            old.delete(&self.device);
        }
        let samples = self.quality.samples;
        self.targets.film = Some(Mirror::sized(&self.device, size, samples)?);
        Ok(())
    }

    pub(crate) fn make_stand_ins(&mut self) -> Result<[HostLayer; 2]> {
        let size = self.targets.output;
        let layout = TextureLayout {
            layers: 2,
            ..TextureLayout::plain(Pixels::Rgba8, size, Filter::Exact, None)
        };
        let texture = self.device.texture(layout)?;
        let image = texture.number();
        self.stand_ins.push(texture);
        Ok([0, 1].map(|layer| HostLayer { image, layer, size }))
    }

    pub(crate) fn put_board(&self, picture: &Texture, place: Mat4, opacity: f32) {
        let device = &self.device;
        let program = &self.programs.board;
        device.depth_state(true, false, None);
        device.write_color(true);
        device.blend(true);
        device.without_attributes(0..6);
        device.use_program(program);
        device.set_board(program, place);
        device.set_texel(program, [opacity, 0.0, 0.0]);
        device.bind_texture(Unit::Source, picture);
        device.draw_quad();
    }

    pub(crate) fn cast_specks(&self, cascade: usize, specks: &Buffer, kinds: &Buffer, count: u32) {
        let program = &self.programs.speck_cast;
        self.device.use_program(program);
        self.device.set_cascade(program, cascade as i32);
        self.throw_specks(program, specks, kinds, 4, count);
    }

    pub(crate) fn put_splats(&self, splats: &ShownSplats<Self>) {
        let device = &self.device;
        let program = &self.programs.splat;
        device.depth_state(true, false, None);
        device.write_color(true);
        device.blend_over();
        device.without_attributes(0..6);
        device.use_program(program);
        device.set_board(program, splats.place);
        device.set_texel(program, [splats.opacity, splats.brightness, 0.0]);
        device.bind_texture(Unit::Source, splats.splats);
        let order = Attribute {
            slot: 0,
            count: 1,
            format: Format::Integer32,
            stride: 4,
            offset: 0,
            per_instance: true,
        };
        device.attribute(splats.order, &order);
        device.draw_strips(4, splats.count);
        device.without_attributes(0..1);
    }

    pub(crate) fn start_far_shade(&mut self) -> Result<()> {
        let device = &self.device;
        if self.extras.far_side != FAR_SHADE_SIDE {
            let far = Shadows::with(device, Pixels::Depth16, FAR_SHADE_SIDE, 1)?;
            std::mem::replace(&mut self.extras.far, far).delete(device);
            self.extras.far_side = FAR_SHADE_SIDE;
            device.bind_texture(Unit::FarShade, &self.extras.far.map);
        }
        device.begin(Some(&self.extras.far.layers[0]), [FAR_SHADE_SIDE; 2], false, true);
        Ok(())
    }

    pub(crate) fn start_ground(&mut self, indices: &Buffer, lens: Mat4, casting: bool) {
        self.casting = casting;
        let programs = &self.programs;
        let program = if casting {
            &programs.ground_cast
        } else {
            &programs.ground
        };
        self.device.use_program(program);
        self.device.set_lens(program, lens);
        self.device.bind_indices(indices);
    }

    pub(crate) fn put_patch(&self, vertices: &Buffer, start: usize, rows: [[f32; 4]; 3], count: u32) {
        let device = &self.device;
        let programs = &self.programs;
        let program = if self.casting {
            &programs.ground_cast
        } else {
            &programs.ground
        };
        device.set_paint(program, rows, 0.0);
        let parts = [
            (4, Format::SignedUnit16, 0),
            (4, Format::SignedUnit16, 8),
            (4, Format::SignedUnit16, 16),
            (4, Format::Unit16, 24),
        ];
        for (slot, (count, format, offset)) in parts.into_iter().enumerate() {
            let attribute = Attribute {
                slot: slot as u32,
                count,
                format,
                stride: size_of::<GroundVertex>() as i32,
                offset: start + offset,
                per_instance: false,
            };
            device.attribute(vertices, &attribute);
        }
        device.draw_indexed(count, 0, false, 1);
    }
}

impl OpenGl {
    pub(crate) fn bind_vertices(&self, frame: &Frame<Self>, step: Step, batch: &Batch) {
        let (device, part) = (&self.device, batch.part);
        self.bind_corners(frame, part, !step.depth_only());
        if part.look.skinned {
            let start = part.influences as usize * INFLUENCE;
            let influence = |slot, format, offset| Attribute {
                slot,
                count: 4,
                format,
                stride: INFLUENCE as i32,
                offset: start + offset,
                per_instance: false,
            };
            device.attribute(frame.influences(), &influence(4, Format::Integer16, 0));
            device.attribute(frame.influences(), &influence(5, Format::Unit16, 8));
        }
        device.attribute(
            frame.visible(),
            &Attribute {
                slot: 3,
                count: 1,
                format: Format::Integer32,
                stride: 4,
                offset: batch.start as usize * 4,
                per_instance: true,
            },
        );
    }
}
