use super::Renderer;
use super::record::Work;
use crate::Canvas;
use crate::frame::FrameData;
use crate::quads::{Quads, QuadsDesc};
use crate::ripples::Stirrer;
use crate::ruts::{Ruts, RutsDesc};
use crate::scene::Board;
use crate::sprites::{Sprites, SpritesDesc};
use crate::tracks::{Footprint, Presser, Splash};
use thrust_core::Result;
use thrust_core::bytemuck::{self, Zeroable};
use thrust_core::math::{Vec2, Vec3};
use thrust_gpu::{BufferKind, Commands, Gpu, Resource, Usage};

impl Renderer {
    pub fn tread(&mut self, print: Footprint) {
        let time = self.previous.map_or(0.0, |frame| frame.time);
        if let Some(tracks) = self.scene.as_mut().and_then(|scene| scene.tracks.as_mut()) {
            tracks.tread(print, time);
        }
    }

    pub fn splash(&mut self, splash: Splash) {
        let time = self.previous.map_or(0.0, |frame| frame.time);
        if let Some(tracks) = self.scene.as_mut().and_then(|scene| scene.tracks.as_mut()) {
            tracks.splash(splash, time);
        }
    }

    pub fn stand(&mut self, place: Option<Vec3>) {
        if let Some(tracks) = self.scene.as_mut().and_then(|scene| scene.tracks.as_mut()) {
            tracks.stand(place);
        }
    }

    pub fn press(&mut self, objects: impl Iterator<Item = Presser>) {
        if let Some(tracks) = self.scene.as_mut().and_then(|scene| scene.tracks.as_mut()) {
            tracks.press(objects);
        }
    }

    pub fn stir_water(&mut self, stirrers: impl Iterator<Item = Stirrer>) {
        if let Some(ripples) = &mut self.ripples {
            ripples.set(stirrers);
        }
    }

    pub fn set_target(&mut self, milliseconds: f32) {
        self.scaler.set_target(milliseconds);
    }

    pub fn paint_board(&mut self, gpu: &mut Gpu, index: usize, canvas: &Canvas) -> Result<()> {
        self.boards.paint(gpu, index, canvas)
    }

    pub fn place_board(&mut self, index: usize, board: Option<Board>) -> Result<()> {
        self.boards.place(index, board)
    }

    pub fn hide_corners(&mut self, gpu: &mut Gpu, eye: usize, outline: &[Vec2]) -> Result<()> {
        self.hidden.set(gpu, eye.min(1), outline)
    }

    pub fn resize(&mut self, gpu: &mut Gpu, output: [u32; 2]) -> Result<()> {
        if output == self.output || output.contains(&0) {
            return Ok(());
        }
        self.targets.resize(gpu, &mut self.graph, output)?;
        self.composed = false;
        if let Some(second) = &mut self.second {
            second.resize(gpu, output)?;
        }
        self.forget_paths(gpu)?;
        self.output = output;
        self.resize_generation(gpu)?;
        self.previous = None;
        self.restart = true;
        if self.dlss_size.take().is_some() {
            self.start_upscaler(gpu)?;
        }
        match self.settings.neural {
            Some(scale) => self.start_neural(gpu, scale),
            None => Ok(()),
        }
    }

    pub fn show_overlay(&mut self, gpu: &mut Gpu, canvas: Option<&Canvas>) -> Result<()> {
        self.overlay_visible = canvas.is_some();
        let Some(canvas) = canvas else { return Ok(()) };
        self.overlay_corner = canvas.corner.unwrap_or_else(|| {
            std::array::from_fn(|axis| self.output[axis].saturating_sub(canvas.size[axis]) / 2)
        });
        let bytes = bytemuck::cast_slice(canvas.pixels());
        let (buffers, _) = match self.overlay {
            Some(overlay) if overlay.1 == canvas.size => overlay,
            old => {
                for buffer in old.into_iter().flat_map(|(buffers, _)| buffers) {
                    gpu.release_buffer(buffer)?;
                }
                self.overlay = None;
                let size = bytes.len() as u64;
                let buffers = [
                    gpu.create_buffer(size, BufferKind::Shared)?,
                    gpu.create_buffer(size, BufferKind::Shared)?,
                ];
                (buffers, canvas.size)
            }
        };
        for buffer in buffers {
            gpu.write(buffer, 0, bytes)?;
        }
        self.overlay = Some((buffers, canvas.size));
        Ok(())
    }

    pub fn set_quads(&mut self, gpu: &mut Gpu, desc: &QuadsDesc<'_>) -> Result<()> {
        if let Some(old) = self.quads.take() {
            self.graph.forget();
            gpu.release_scope(old.scope)?;
        }
        let (mut quads, scope) = gpu.scoped(|gpu| Quads::new(gpu, desc))?;
        quads.scope = scope;
        self.quads = Some(quads);
        Ok(())
    }

    pub fn quads(&mut self) -> Option<&mut Quads> {
        self.quads.as_mut()
    }

    pub fn set_sprites(&mut self, gpu: &mut Gpu, desc: &SpritesDesc<'_>) -> Result<()> {
        if let Some(old) = self.sprites.take() {
            self.graph.forget();
            gpu.release_scope(old.scope)?;
        }
        let (mut sprites, scope) = gpu.scoped(|gpu| Sprites::new(gpu, desc))?;
        sprites.scope = scope;
        self.sprites = Some(sprites);
        Ok(())
    }

    pub fn sprites(&mut self) -> Option<&mut Sprites> {
        self.sprites.as_mut()
    }

    pub fn set_ruts(&mut self, gpu: &mut Gpu, desc: &RutsDesc) -> Result<()> {
        if let Some(old) = self.ruts.take() {
            self.graph.forget();
            gpu.release_scope(old.scope)?;
        }
        let (mut ruts, scope) = gpu.scoped(|gpu| Ruts::new(gpu, desc))?;
        ruts.scope = scope;
        self.ruts = Some(ruts);
        Ok(())
    }

    pub fn ruts(&mut self) -> Option<&mut Ruts> {
        self.ruts.as_mut()
    }

    pub(super) fn declare_quads(&mut self, gpu: &Gpu, clear: bool) -> Result<()> {
        let Some(quads) = &self.quads else {
            return Ok(());
        };
        let count = quads.list().len() as u32;
        if count == 0 && !clear {
            return Ok(());
        }
        let push = quads.push_data(gpu, self.output, self.settings.paper_white)?;
        for screen in [Some(self.screen()), self.generated_picture()]
            .into_iter()
            .flatten()
        {
            self.graph
                .pass("quads", Work::Quads(push, count, clear, screen))
                .writes(Usage::Target, &[Resource::Image(screen)]);
        }
        Ok(())
    }

    pub fn render_interface<'a>(&mut self, gpu: &'a mut Gpu) -> Result<Commands<'a>> {
        gpu.wait_frame(&mut self.timings)?;
        if let Some(quads) = &mut self.quads {
            quads.upload(gpu)?;
        }
        self.rest_generation();
        self.graph.begin();
        self.declare_quads(gpu, true)?;
        self.graph.prepare(gpu)?;
        let mut commands = gpu.begin_frame()?;
        let data = FrameData::zeroed();
        self.graph.execute(&mut commands, |commands, name, work| {
            self.record(commands, name, work, &data)
        })?;
        Ok(commands)
    }
}
