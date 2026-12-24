use super::Renderer;
use crate::canvas::Canvas;
use thrust_core::{Result, bytemuck};
use thrust_gpu::{BufferKind, Gpu};

impl Renderer {
    pub fn resize(&mut self, gpu: &mut Gpu, output: [u32; 2]) -> Result<()> {
        if output == self.output || output.contains(&0) {
            return Ok(());
        }
        self.targets.resize(gpu, &mut self.graph, output)?;
        if let Some(second) = &mut self.second {
            second.resize(gpu, output)?;
        }
        self.forget_paths(gpu)?;
        self.output = output;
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
        let bytes = bytemuck::cast_slice(&canvas.pixels);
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
