use crate::device::{Block, Buffer, Device, Target, Unit};
use crate::extras::Extras;
use crate::finish::{cover, finish};
use crate::programs::{Programs, share_programs};
use crate::targets::{Shadows, Targets};
use crate::texture::Texture;
use thrust_core::math::Mat4;
use thrust_core::{Error, HostLayer, Result};
use thrust_platform::GlContext;
use thrust_raster::backend::{
    Aim, Backend, Batch, BufferKind, BufferUse, Filter, Frame, FrameData, GlobeData, INDEX, LampData, Limits,
    Look, Paint, Part, Pixels, Step, Target as Pass, TextureLayout,
};
use thrust_raster::{Quality, RendererConfig, SurfaceShader};

const SHADOW_OFFSET: [f32; 2] = [1.6, 2.0];
const MOST_LAYERS: usize = 16;

pub struct OpenGl {
    pub(crate) device: Device,
    pub(crate) programs: Programs,
    pub(crate) extras: Extras,
    lens: Mat4,
    pass: Pass,
    pub(crate) window: Option<[i32; 4]>,
    timing: bool,
    targets: Targets,
    shadows: Shadows,
    shadow_side: u32,
    overlay: Option<Texture>,
    aim: Aim,
    layers: Vec<(HostLayer, Target)>,
    stand_ins: Vec<Texture>,
    pub(crate) casting: bool,
    surface_shaders: Vec<SurfaceShader>,
    quality: Quality,
}

impl Backend for OpenGl {
    type Context = GlContext;
    type Buffer = Buffer;
    type Texture = Texture;

    fn new(context: GlContext, config: &RendererConfig) -> Result<Self> {
        let mut device = Device::new(context)?;
        device.choose_coding(config.coding)?;
        let quality = config
            .quality
            .checked(device.can.samples, device.can.largest_texture);
        Ok(Self {
            programs: Programs::new(&device, &quality, &[])?,
            targets: Targets::new(&device, config.output, &quality)?,
            shadows: Shadows::new(&device, &quality)?,
            extras: Extras::new(&device, &quality)?,
            lens: Mat4::IDENTITY,
            pass: Pass::Scene,
            window: None,
            timing: false,
            shadow_side: quality.shadow_side,
            overlay: None,
            aim: Aim::default(),
            layers: Vec::with_capacity(MOST_LAYERS),
            stand_ins: Vec::new(),
            surface_shaders: Vec::new(),
            casting: false,
            quality,
            device,
        })
    }

    fn limits(&self) -> Limits {
        let can = &self.device.can;
        Limits {
            coding: can.coding,
            largest_texture: can.largest_texture,
            uniform_alignment: can.uniform_alignment,
            samples: can.samples,
            hides_covered: can.embedded,
            exact_timer: self.device.has_timers() && !cfg!(target_os = "macos"),
            studio: true,
            shelter: true,
            effects: true,
        }
    }

    fn change_quality(&mut self, quality: &Quality) -> Result<()> {
        let device = &self.device;
        let programs = if share_programs(&self.quality, quality) {
            None
        } else {
            Some(Programs::new(device, quality, &self.surface_shaders)?)
        };
        let targets = Targets::new(device, self.targets.output, quality)?;
        let shadows = Shadows::new(device, quality)?;
        let extras = Extras::new(device, quality)?;
        std::mem::replace(&mut self.extras, extras).delete(device);
        if let Some(programs) = programs {
            std::mem::replace(&mut self.programs, programs).delete(device);
        }
        std::mem::replace(&mut self.targets, targets).delete(device);
        std::mem::replace(&mut self.shadows, shadows).delete(device);
        self.shadow_side = quality.shadow_side;
        self.quality = *quality;
        Ok(())
    }

    fn resize(&mut self, output: [u32; 2], quality: &Quality) -> Result<()> {
        let targets = Targets::new(&self.device, output, quality)?;
        std::mem::replace(&mut self.targets, targets).delete(&self.device);
        Ok(())
    }

    fn output(&self) -> [u32; 2] {
        self.targets.output
    }

    fn inner(&self) -> [u32; 2] {
        self.targets.inner
    }

    fn target_bytes(&self) -> usize {
        self.targets.bytes() + self.shadows.map.bytes + self.extras.bytes()
    }

    fn buffer(&self, kind: BufferKind, size: usize, usage: BufferUse) -> Result<Buffer> {
        self.device.buffer(kind, size, usage)
    }

    fn write_buffer(&self, buffer: &Buffer, offset: usize, bytes: &[u8]) -> Result<()> {
        self.device.write_buffer(buffer, offset, bytes)
    }

    fn delete_buffer(&self, buffer: Buffer) {
        self.device.without_attributes(0..6);
        self.device.delete_buffer(buffer);
    }

    fn buffer_bytes(buffer: &Buffer) -> usize {
        buffer.size()
    }

    fn texture(&self, layout: TextureLayout) -> Result<Texture> {
        self.device.texture(layout)
    }

    fn write_texture(&self, texture: &Texture, level: u32, place: [usize; 4], bytes: &[u8]) -> Result<()> {
        self.device.write_texture(texture, level, place, bytes)
    }

    fn delete_texture(&self, texture: Texture) {
        self.device.delete_texture(texture);
    }

    fn texture_bytes(texture: &Texture) -> usize {
        texture.bytes
    }

    fn make_current(&self) -> Result<()> {
        self.device.make_current()
    }

    fn check(&self, what: &str) -> Result<()> {
        self.device.check(what)
    }

    fn begin_frame(&mut self) -> Result<()> {
        Ok(())
    }

    fn begin_drawing(&mut self, frame: &Frame<Self>) {
        let device = &self.device;
        device.bind_block(Block::Frame, frame.frame(), 0, size_of::<FrameData>());
        device.bind_block(Block::Globes, frame.globes(), 0, size_of::<GlobeData>());
        device.bind_block(Block::Lamps, frame.lamps(), 0, size_of::<LampData>());
        let (surfaces, offset, size) = frame.surface(0);
        device.bind_block(Block::Surface, surfaces, offset, size);
        device.bind_texture(Unit::Sky, frame.sky());
        device.bind_texture(Unit::Cells, frame.cells());
        device.bind_texture(Unit::Shelter, frame.shelter());
        device.bind_texture(Unit::Instances, frame.instances());
        let [bones, morphs] = frame.bones_and_morphs();
        device.bind_texture(Unit::Bones, bones);
        device.bind_texture(Unit::Morphs, morphs);
        device.bind_indices(frame.indices());
        device.bind_texture(Unit::Probe, &self.extras.nothing);
        device.bind_texture(Unit::LampShadow, &self.extras.lamps.map);
        device.bind_texture(Unit::FarShade, &self.extras.far.map);
        device.bind_texture(Unit::Shadow, &self.shadows.map);
        if let Some(mirror) = &self.targets.mirror {
            device.bind_texture(Unit::Mirror, &mirror.picture);
        }
        if !std::mem::replace(&mut self.timing, true) {
            device.start_timer();
        }
    }

    fn begin_target(&mut self, frame: &Frame<Self>, target: Pass) -> Result<()> {
        self.pass = target;
        self.window = frame.window().filter(|_| target == Pass::Mirror);
        let device = &self.device;
        match target {
            Pass::Shadow(layer) => {
                device.begin(
                    Some(&self.shadows.layers[layer]),
                    [self.shadow_side; 2],
                    false,
                    true,
                );
            }
            Pass::LampShadow(layer) => {
                let side = self.extras.lamp_side;
                device.begin(Some(&self.extras.lamps.layers[layer]), [side; 2], false, true);
            }
            Pass::Probe(face) => {
                let (cube, side) = (&self.extras.probe, self.extras.probe_side);
                device.bind_texture(Unit::Shadow, &self.shadows.map);
                if let Some(target) = &self.extras.probe_target {
                    device.aim_at_face(target, cube, face);
                    device.begin(Some(target), [side; 2], true, true);
                }
            }
            Pass::Mirror | Pass::Scene => {
                device.bind_texture(Unit::Shadow, &self.shadows.map);
                device.bind_texture(Unit::Probe, &self.extras.probe);
                match self.targets.mirror.as_ref().filter(|_| target == Pass::Mirror) {
                    Some(mirror) => device.begin(Some(&mirror.scene), mirror.size, true, true),
                    None => device.begin(Some(&self.targets.scene), self.targets.inner, true, true),
                }
            }
        }
        Ok(())
    }

    fn set_step(&mut self, step: Step) {
        let device = &self.device;
        let shadow = step.casts();
        let writes = shadow || matches!(step, Step::Early | Step::Solid);
        device.depth_state(true, writes, shadow.then_some(SHADOW_OFFSET));
        device.scissor(self.window);
        match step {
            Step::Veil | Step::Particles => device.blend_over(),
            Step::Tint => device.blend_with(glow::ZERO, glow::SRC_COLOR),
            Step::Glass => device.blend_with(glow::ONE, glow::ONE),
            Step::Water => device.blend(!matches!(self.pass, Pass::Probe(_))),
            _ => device.blend(step == Step::Paint),
        }
        device.write_color(!step.depth_only());
        device.without_attributes(0..6);
    }

    fn set_look(&mut self, step: Step, look: Look) {
        let program = self.programs.of(step, look);
        self.device.use_program(program);
        match step {
            Step::Shadow(cascade) => self.device.set_cascade(program, cascade as i32),
            Step::LampShadow(_) => {
                self.device.set_cascade(program, -1);
                self.device.set_lens(program, self.lens);
            }
            _ => {}
        }
        if !look.skinned {
            self.device.without_attributes(4..6);
        }
    }

    fn set_material(&mut self, frame: &Frame<Self>, step: Step, material: u32) {
        let (surfaces, offset, size) = frame.surface(material);
        self.device.bind_block(Block::Surface, surfaces, offset, size);
        let [albedo, arm, normal] = frame.textures(material);
        self.device.bind_texture(Unit::Albedo, albedo);
        if !step.depth_only() {
            self.device.bind_texture(Unit::Arm, arm);
            self.device.bind_texture(Unit::Normal, normal);
        }
    }

    fn draw_batch(&mut self, frame: &Frame<Self>, step: Step, batch: &Batch) {
        let part = batch.part;
        if part.look.skinned {
            let program = self.programs.of(step, part.look);
            self.device.set_morphs(program, part.morphs);
        }
        self.bind_vertices(frame, step, batch);
        let start = part.first_index as usize * INDEX;
        self.device
            .draw_indexed(part.indices, start, part.wide, batch.count);
    }

    fn draw_sky(&mut self) {
        self.device.use_program(&self.programs.sky);
        self.device.draw_screen();
    }

    fn draw_board(&mut self, picture: &Texture, place: Mat4, opacity: f32) {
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

    fn mirror_size(&self) -> [u32; 2] {
        let mirror = self.targets.mirror.as_ref();
        mirror.map_or(self.targets.inner, |mirror| mirror.size)
    }

    fn set_lens(&mut self, lens: Mat4) {
        self.lens = lens;
    }

    fn set_paint(&mut self, frame: &Frame<Self>, paint: &Paint) {
        self.start_paint(frame, paint);
    }

    fn draw_painted(&mut self, frame: &Frame<Self>, part: &Part, instance: u32) {
        self.paint_part(frame, part, instance);
    }

    fn add_surface_shader(&mut self, shader: &SurfaceShader) -> Result<()> {
        self.programs.add(&self.device, &self.quality, shader)?;
        self.surface_shaders.push(shader.clone());
        Ok(())
    }

    fn has_ground(&self) -> bool {
        true
    }

    fn begin_ground(&mut self, indices: &Buffer, lens: Mat4) {
        self.start_ground(indices, lens, false);
    }

    fn draw_patch(&mut self, vertices: &Buffer, start: usize, rows: [[f32; 4]; 3], count: u32) {
        self.put_patch(vertices, start, rows, count);
    }

    fn begin_far_shade(&mut self) -> Result<()> {
        self.start_far_shade()
    }

    fn begin_ground_cast(&mut self, indices: &Buffer, lens: Mat4) {
        self.start_ground(indices, lens, true);
    }

    fn end_ground(&mut self, frame: &Frame<Self>) {
        self.device.without_attributes(0..6);
        self.device.bind_indices(frame.indices());
    }

    fn forget_depth(&mut self) {
        self.device.clear_depth();
    }

    fn draw_particles(&mut self, specks: &Buffer, kinds: &Buffer, count: u32) {
        self.throw_specks(specks, kinds, count);
    }

    fn end_target(&mut self) {
        let device = &self.device;
        device.scissor(None);
        device.blend(false);
        device.write_color(true);
        match (self.pass, &self.targets.mirror) {
            (Pass::Probe(_), _) => device.shrink(&self.extras.probe),
            (Pass::Mirror, Some(mirror)) => {
                if let Some(resolved) = &mirror.resolved {
                    device.resolve(&mirror.scene, resolved, mirror.size);
                }
                device.discard(&mirror.scene, mirror.resolved.is_some());
            }
            _ => {}
        }
    }

    fn end_drawing(&mut self) -> Result<()> {
        let aimed = self.aim.layer;
        let found = self.layers.iter().find(|(layer, _)| Some(*layer) == aimed);
        let layer = found.map(|(_, target)| target);
        finish(&self.device, &self.targets, &self.programs, layer);
        if let Some(overlay) = self.overlay.as_ref().filter(|_| layer.is_none()) {
            cover(&self.device, &self.targets, &self.programs, overlay);
        }
        if self.aim.is_last() {
            self.timing = false;
            self.device.stop_timer();
        }
        Ok(())
    }

    fn aim(&mut self, aim: Aim) -> Result<()> {
        self.aim = aim;
        let Some(layer) = aim.layer else {
            return Ok(());
        };
        if layer.size != self.targets.output {
            return Err(Error::new(
                "raster.eyes",
                "the layer has another size than the picture",
            ));
        }
        if self.layers.iter().any(|(known, _)| *known == layer) {
            return Ok(());
        }
        if self.layers.len() == MOST_LAYERS {
            let (_, oldest) = self.layers.remove(0);
            self.device.delete_target(oldest);
        }
        let target = self.device.layer_target(layer)?;
        self.layers.push((layer, target));
        Ok(())
    }

    fn stand_in_layers(&mut self) -> Result<[HostLayer; 2]> {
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

    fn read_layer(&mut self, layer: HostLayer) -> Result<Vec<u8>> {
        let target = self.device.layer_target(layer)?;
        let pixels = self.device.read_picture(&target, layer.size);
        self.device.delete_target(target);
        self.device.check("read layer")?;
        Ok(pixels)
    }

    fn show_overlay(&mut self, picture: Option<([u32; 2], &[u8])>) -> Result<()> {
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

    fn gpu_milliseconds(&self) -> Option<f32> {
        self.device.timer()
    }

    fn present(&mut self) -> Result<()> {
        self.device.present(self.targets.output)?;
        if self.device.can.starts_later {
            self.programs.start_next(&self.device)?;
        }
        Ok(())
    }

    fn read_picture(&self) -> Result<Vec<u8>> {
        if self.device.has_window() && self.targets.inner != self.targets.output {
            return Err(Error::new(
                "gl.picture",
                "a scaled picture is only kept without a window",
            ));
        }
        let target = match &self.targets.screen {
            Some((target, _)) => target,
            None => self.targets.finished(),
        };
        let pixels = self.device.read_picture(target, self.targets.output);
        self.device.check("read picture")?;
        Ok(pixels)
    }

    fn wait_idle(&self) -> Result<()> {
        self.device.wait_idle();
        Ok(())
    }

    fn describe(&self) -> String {
        self.device.describe()
    }

    fn problems(&self) -> u32 {
        self.device.problems()
    }
}
