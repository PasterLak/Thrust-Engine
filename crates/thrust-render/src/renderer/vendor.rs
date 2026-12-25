use super::Renderer;
#[cfg(all(feature = "dlss", windows))]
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
        gpu.configure_neural(&beside.unwrap_or_else(|| sdk.join("neural")), size)?;
        self.neural_size = Some(size);
        Ok(())
    }

    #[cfg(not(all(feature = "dlss", windows)))]
    pub(super) fn start_neural(&mut self, _: &mut Gpu, _: f32) -> Result<()> {
        Err(Error::new("render.neural", "built without DLSS"))
    }

    #[cfg(all(feature = "dlss", windows))]
    pub(super) fn find_dlss(gpu: &mut Gpu) -> Result<()> {
        gpu.start_dlss(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../third_party/sdk/dlss/bin"))
    }

    #[cfg(not(all(feature = "dlss", windows)))]
    pub(super) fn find_dlss(_: &mut Gpu) -> Result<()> {
        Err(Error::new("render.dlss", "built without DLSS"))
    }

    #[cfg(all(feature = "dlss", windows))]
    pub(super) fn start_dlss(&mut self, gpu: &mut Gpu) -> Result<()> {
        use thrust_gpu::DlssMode;
        let mode = match self.settings.upscaler {
            Upscaler::DlssNative => DlssMode::Native,
            Upscaler::DlssQuality => DlssMode::Quality,
            Upscaler::DlssBalanced => DlssMode::Balanced,
            Upscaler::DlssPerformance => DlssMode::Performance,
            _ => return Ok(()),
        };
        Self::find_dlss(gpu)?;
        let mut outcome = Ok(());
        if self.settings.ray_reconstruction {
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
    pub(super) fn start_dlss(&mut self, gpu: &mut Gpu) -> Result<()> {
        Self::find_dlss(gpu)
    }
}
