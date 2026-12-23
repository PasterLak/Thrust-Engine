use super::Renderer;
use crate::settings::Upscaler;
#[cfg(all(feature = "dlss", windows))]
use std::path::PathBuf;
#[cfg(not(all(feature = "dlss", windows)))]
use thrust_core::Error;
use thrust_core::Result;
use thrust_gpu::Gpu;

impl Renderer {
    #[cfg(all(feature = "dlss", windows))]
    pub(super) fn start_neural(&mut self, gpu: &mut Gpu, scale: f32) -> Result<()> {
        let sdk = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../third_party/sdk/dlss");
        let beside = std::env::current_exe()
            .ok()
            .and_then(|path| Some(path.parent()?.join("neural")))
            .filter(|folder| folder.is_dir());
        gpu.start_dlss(&sdk.join("bin"))?;
        let size = self
            .output
            .map(|extent| (extent as f32 * scale / 8.0).round() as u32 * 8);
        let size = [size[0].min(self.output[0]), size[1].min(self.output[1])];
        self.targets.ensure_neural(gpu, self.output)?;
        gpu.configure_neural(&beside.unwrap_or_else(|| sdk.join("neural")), size)?;
        self.neural_size = Some(size);
        Ok(())
    }

    #[cfg(not(all(feature = "dlss", windows)))]
    pub(super) fn start_neural(&mut self, _: &mut Gpu, _: f32) -> Result<()> {
        Err(Error::new("render.neural", "built without DLSS"))
    }

    #[cfg(all(feature = "dlss", windows))]
    pub(super) fn start_upscaler(&mut self, gpu: &mut Gpu) -> Result<()> {
        use thrust_gpu::DlssMode;
        let mode = match self.settings.upscaler {
            Upscaler::BuiltIn => return Ok(()),
            Upscaler::DlssNative => DlssMode::Native,
            Upscaler::DlssQuality => DlssMode::Quality,
            Upscaler::DlssBalanced => DlssMode::Balanced,
            Upscaler::DlssPerformance => DlssMode::Performance,
        };
        gpu.start_dlss(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../third_party/sdk/dlss/bin"))?;
        self.targets.ensure_upscaler_depth(gpu, self.output)?;
        let mut outcome = Ok(());
        if self.settings.ray_reconstruction {
            self.targets.ensure_guides(gpu, self.output)?;
            match gpu.configure_dlss(mode, self.output, true) {
                Ok(size) => self.dlss_size = Some(size),
                Err(error) => {
                    self.settings.ray_reconstruction = false;
                    outcome = Err(error);
                }
            }
        }
        if self.dlss_size.is_none() {
            self.dlss_size = Some(gpu.configure_dlss(mode, self.output, false)?);
        }
        outcome
    }

    #[cfg(not(all(feature = "dlss", windows)))]
    pub(super) fn start_upscaler(&mut self, _: &mut Gpu) -> Result<()> {
        match self.settings.upscaler {
            Upscaler::BuiltIn => Ok(()),
            _ => Err(Error::new("render.dlss", "built without DLSS")),
        }
    }
}
