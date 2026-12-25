use crate::device::{Attribute, Block, Buffer, Device, Format, Unit};
use crate::programs::Programs;
use crate::targets::{Shadows, Targets};
use crate::texture::Texture;
use thrust_core::{Error, Result};
use thrust_platform::GlContext;
use thrust_raster::backend::{
    Backend, Batch, BufferKind, BufferUse, Filter, Frame, FrameData, INDEX, INFLUENCE, LampData, Limits,
    Look, Pixels, Step, Target, TextureLayout, VERTEX,
};
use thrust_raster::{Quality, RendererConfig};

const SHADOW_OFFSET: [f32; 2] = [1.6, 2.0];
const SHARPENING: f32 = 0.35;

pub struct OpenGl {
    device: Device,
    programs: Programs,
    targets: Targets,
    shadows: Shadows,
    shadow_side: u32,
    overlay: Option<Texture>,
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
            programs: Programs::new(&device, &quality)?,
            targets: Targets::new(&device, config.output, &quality)?,
            shadows: Shadows::new(&device, &quality)?,
            shadow_side: quality.shadow_side,
            overlay: None,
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
            exact_timer: !cfg!(target_os = "macos"),
            studio: true,
        }
    }

    fn change_quality(&mut self, quality: &Quality) -> Result<()> {
        let device = &self.device;
        let programs = Programs::new(device, quality)?;
        let targets = Targets::new(device, self.targets.output, quality)?;
        let shadows = Shadows::new(device, quality)?;
        std::mem::replace(&mut self.programs, programs).delete(device);
        std::mem::replace(&mut self.targets, targets).delete(device);
        std::mem::replace(&mut self.shadows, shadows).delete(device);
        self.shadow_side = quality.shadow_side;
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
        self.targets.bytes() + self.shadows.map.bytes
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
        device.bind_block(Block::Lamps, frame.lamps(), 0, size_of::<LampData>());
        device.bind_texture(Unit::Sky, frame.sky());
        device.bind_texture(Unit::Cells, frame.cells());
        device.bind_texture(Unit::Instances, frame.instances());
        let [bones, morphs] = frame.bones_and_morphs();
        device.bind_texture(Unit::Bones, bones);
        device.bind_texture(Unit::Morphs, morphs);
        device.bind_indices(frame.indices());
        device.start_timer();
    }

    fn begin_target(&mut self, _: &Frame<Self>, target: Target) -> Result<()> {
        let device = &self.device;
        match target {
            Target::Shadow(layer) => {
                device.begin(
                    Some(&self.shadows.layers[layer]),
                    [self.shadow_side; 2],
                    false,
                    true,
                );
            }
            Target::Scene => {
                device.bind_texture(Unit::Shadow, &self.shadows.map);
                device.begin(Some(&self.targets.scene), self.targets.inner, true, true);
            }
        }
        Ok(())
    }

    fn set_step(&mut self, step: Step) {
        let device = &self.device;
        let shadow = matches!(step, Step::Shadow(_));
        let writes = shadow || matches!(step, Step::Early | Step::Solid);
        device.depth_state(true, writes, shadow.then_some(SHADOW_OFFSET));
        if step == Step::Veil {
            device.blend_over();
        } else {
            device.blend(step == Step::Water);
        }
        device.write_color(!step.depth_only());
        device.without_attributes(0..6);
    }

    fn set_look(&mut self, step: Step, look: Look) {
        let program = self.programs.of(step, look);
        self.device.use_program(program);
        if let Step::Shadow(cascade) = step {
            self.device.set_cascade(program, cascade);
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

    fn end_target(&mut self) {
        self.device.blend(false);
        self.device.write_color(true);
    }

    fn end_drawing(&mut self) -> Result<()> {
        finish(&self.device, &self.targets, &self.programs);
        if let Some(overlay) = &self.overlay {
            cover(&self.device, &self.targets, &self.programs, overlay);
        }
        self.device.stop_timer();
        Ok(())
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
        self.device.present(self.targets.output)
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

fn finish(device: &Device, targets: &Targets, programs: &Programs) {
    match &targets.resolved {
        Some(resolved) => {
            device.resolve(&targets.scene, resolved, targets.inner);
            device.discard(&targets.scene, true);
        }
        None => device.discard(&targets.scene, false),
    }
    let target = match (&targets.screen, device.has_window()) {
        (Some((target, _)), _) => Some(target),
        (None, true) => None,
        (None, false) => return,
    };
    let scaled = targets.inner != targets.output;
    let texel = |side: u32| 1.0 / side as f32;
    device.depth_state(false, false, None);
    device.begin(target, targets.output, true, false);
    device.use_program(&programs.copy);
    device.set_texel(
        &programs.copy,
        [
            texel(targets.inner[0]),
            texel(targets.inner[1]),
            if scaled { SHARPENING } else { 0.0 },
        ],
    );
    device.bind_texture(Unit::Source, &targets.picture);
    device.draw_screen();
}

fn cover(device: &Device, targets: &Targets, programs: &Programs, overlay: &Texture) {
    let target = match &targets.screen {
        Some((target, _)) => Some(target),
        None if device.has_window() => None,
        None => Some(targets.finished()),
    };
    device.depth_state(false, false, None);
    device.begin(target, targets.output, false, false);
    device.use_program(&programs.overlay);
    device.bind_texture(Unit::Source, overlay);
    device.blend(true);
    device.draw_screen();
    device.blend(false);
}

impl OpenGl {
    fn bind_vertices(&self, frame: &Frame<Self>, step: Step, batch: &Batch) {
        let (device, part) = (&self.device, batch.part);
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
        if !step.depth_only() {
            device.attribute(frame.vertices(), &vertex(1, 2, Format::SignedUnit16, 12));
        }
        device.attribute(frame.vertices(), &vertex(2, 2, Format::Float, 16));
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
