use crate::device::{Attribute, Block, Buffer, Device, Format, Unit};
use crate::programs::Programs;
use crate::targets::{Shadows, Targets};
use crate::texture::Texture;
use thrust_core::{Error, Result};
use thrust_platform::GlContext;
use thrust_raster::backend::{
    Backend, Batch, BufferKind, BufferUse, CASCADES, Frame, FrameData, INDEX, INFLUENCE, LampData, Limits,
    TextureLayout, VERTEX,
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

    fn draw(&mut self, frame: &Frame<Self>) -> Result<()> {
        let (device, programs, targets) = (&self.device, &self.programs, &self.targets);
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
        device.blend(false);
        let pass = Pass {
            device,
            frame,
            programs,
        };
        device.depth_state(true, true, Some(SHADOW_OFFSET));
        for (layer, target) in self.shadows.layers.iter().enumerate().take(CASCADES) {
            device.begin(Some(target), [self.shadow_side; 2], false, true);
            if layer < frame.lit_cascades() {
                pass.draw(layer + 1, Some(layer), false);
            }
        }
        device.bind_texture(Unit::Shadow, &self.shadows.map);
        device.begin(Some(&targets.scene), targets.inner, true, true);
        device.depth_state(true, true, None);
        pass.draw(0, None, false);
        device.depth_state(true, false, None);
        device.use_program(&programs.sky);
        device.draw_screen();
        device.blend(true);
        pass.draw(0, None, true);
        device.blend(false);
        finish(device, targets, programs);
        device.stop_timer();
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

struct Pass<'a> {
    device: &'a Device,
    frame: &'a Frame<'a, OpenGl>,
    programs: &'a Programs,
}

impl Pass<'_> {
    fn draw(&self, view: usize, cascade: Option<usize>, water: bool) {
        let (device, frame) = (self.device, self.frame);
        let shadow = cascade.is_some();
        device.without_attributes(0..6);
        let mut look = None;
        let mut material = None;
        for batch in frame.batches(view, water) {
            let part = batch.part;
            let program = if shadow {
                self.programs.shadow_of(part.look)
            } else {
                self.programs.of(part.look)
            };
            if look != Some(part.look) {
                look = Some(part.look);
                device.use_program(program);
                if let Some(cascade) = cascade {
                    device.set_cascade(program, cascade);
                }
                if !part.look.skinned {
                    device.without_attributes(4..6);
                }
            }
            let textured = !shadow || part.look.cutout;
            if textured && material != Some(part.material) {
                material = Some(part.material);
                self.bind_material(part.material, !shadow);
            }
            if part.look.skinned {
                device.set_morphs(program, part.morphs);
            }
            self.bind_vertices(&batch, shadow);
            let start = part.first_index as usize * INDEX;
            device.draw_indexed(part.indices, start, part.wide, batch.count);
        }
    }

    fn bind_material(&self, material: u32, whole: bool) {
        let (surfaces, offset, size) = self.frame.surface(material);
        self.device.bind_block(Block::Surface, surfaces, offset, size);
        let [albedo, arm, normal] = self.frame.textures(material);
        self.device.bind_texture(Unit::Albedo, albedo);
        if whole {
            self.device.bind_texture(Unit::Arm, arm);
            self.device.bind_texture(Unit::Normal, normal);
        }
    }

    fn bind_vertices(&self, batch: &Batch, shadow: bool) {
        let (device, frame, part) = (self.device, self.frame, batch.part);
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
        if !shadow {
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
