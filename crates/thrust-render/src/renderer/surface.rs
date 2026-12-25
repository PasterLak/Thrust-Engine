use super::Renderer;
use crate::Canvas;
use crate::ripples::Stirrer;
use crate::scene::Board;
use crate::tracks::{Footprint, Presser, Splash};
use thrust_core::math::{Vec2, Vec3};
use thrust_core::{Result, bytemuck};
use thrust_gpu::{BufferKind, Gpu};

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
                    gpu.create_buffer(size, BufferKind::Upload)?,
                    gpu.create_buffer(size, BufferKind::Upload)?,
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
}
