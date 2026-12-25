use super::Renderer;
use super::projection::NEAR_PLANE;
use crate::frame::FrameData;
use crate::settings::{Settings, Upscaler};
use thrust_core::Result;
use thrust_gpu::{Commands, Gpu, UpscalerInputs, UpscalerQuality, UpscalerVendor};

#[derive(Debug)]
pub struct UpscalerSupport {
    pub vendor: UpscalerVendor,
    pub version: Result<String>,
}

const VENDORS: [UpscalerVendor; 3] = [UpscalerVendor::Dlss, UpscalerVendor::Fsr, UpscalerVendor::Xess];

impl Upscaler {
    pub fn new(vendor: UpscalerVendor, quality: UpscalerQuality) -> Self {
        type Q = UpscalerQuality;
        match (vendor, quality) {
            (UpscalerVendor::Dlss, Q::Native) => Self::DlssNative,
            (UpscalerVendor::Dlss, Q::Quality) => Self::DlssQuality,
            (UpscalerVendor::Dlss, Q::Balanced) => Self::DlssBalanced,
            (UpscalerVendor::Dlss, Q::Performance) => Self::DlssPerformance,
            (UpscalerVendor::Fsr, Q::Native) => Self::FsrNative,
            (UpscalerVendor::Fsr, Q::Quality) => Self::FsrQuality,
            (UpscalerVendor::Fsr, Q::Balanced) => Self::FsrBalanced,
            (UpscalerVendor::Fsr, Q::Performance) => Self::FsrPerformance,
            (UpscalerVendor::Xess, Q::Native) => Self::XessNative,
            (UpscalerVendor::Xess, Q::Quality) => Self::XessQuality,
            (UpscalerVendor::Xess, Q::Balanced) => Self::XessBalanced,
            (UpscalerVendor::Xess, Q::Performance) => Self::XessPerformance,
        }
    }

    pub fn vendor(self) -> Option<UpscalerVendor> {
        match self {
            Self::BuiltIn => None,
            Self::DlssNative | Self::DlssQuality | Self::DlssBalanced | Self::DlssPerformance => {
                Some(UpscalerVendor::Dlss)
            }
            Self::FsrNative | Self::FsrQuality | Self::FsrBalanced | Self::FsrPerformance => {
                Some(UpscalerVendor::Fsr)
            }
            Self::XessNative | Self::XessQuality | Self::XessBalanced | Self::XessPerformance => {
                Some(UpscalerVendor::Xess)
            }
        }
    }

    pub fn quality(self) -> Option<UpscalerQuality> {
        match self {
            Self::BuiltIn => None,
            Self::DlssNative | Self::FsrNative | Self::XessNative => Some(UpscalerQuality::Native),
            Self::DlssQuality | Self::FsrQuality | Self::XessQuality => Some(UpscalerQuality::Quality),
            Self::DlssBalanced | Self::FsrBalanced | Self::XessBalanced => Some(UpscalerQuality::Balanced),
            Self::DlssPerformance | Self::FsrPerformance | Self::XessPerformance => {
                Some(UpscalerQuality::Performance)
            }
        }
    }
}

impl Renderer {
    pub(super) fn apply_upscaling(&mut self, gpu: &mut Gpu, settings: Settings) -> Result<()> {
        let switched = settings.upscaler != self.settings.upscaler
            || settings.ray_reconstruction != self.settings.ray_reconstruction;
        if settings.scale != self.settings.scale {
            self.scaler.set_fixed(settings.scale);
        }
        let neural = settings.neural != self.settings.neural;
        self.settings = settings;
        if neural {
            self.neural_size = None;
            self.restart = true;
            if let Some(scale) = settings.neural
                && let Err(error) = self.start_neural(gpu, scale)
            {
                self.settings.neural = None;
                return Err(error);
            }
        }
        if !switched {
            return Ok(());
        }
        self.restart = true;
        self.dlss_size = None;
        let outcome = self.start_upscaler(gpu);
        if outcome.is_err() && self.dlss_size.is_none() {
            self.settings.upscaler = Upscaler::BuiltIn;
        }
        outcome
    }

    pub fn upscalers(gpu: &mut Gpu) -> [UpscalerSupport; 3] {
        VENDORS.map(|vendor| UpscalerSupport {
            vendor,
            version: match vendor {
                UpscalerVendor::Dlss => Self::find_dlss(gpu).map(|()| "NGX".to_owned()),
                _ => gpu.probe_upscaler(vendor),
            },
        })
    }

    pub(super) fn start_upscaler(&mut self, gpu: &mut Gpu) -> Result<()> {
        let upscaler = self.settings.upscaler;
        match (upscaler.vendor(), upscaler.quality()) {
            (Some(vendor @ (UpscalerVendor::Fsr | UpscalerVendor::Xess)), Some(quality)) => {
                self.dlss_size = Some(gpu.configure_upscaler(vendor, quality, self.output)?);
                Ok(())
            }
            (vendor, _) => {
                gpu.stop_upscaler()?;
                vendor.map_or(Ok(()), |_| self.start_dlss(gpu))
            }
        }
    }

    pub(super) fn run_upscaler(
        &self,
        commands: &mut Commands<'_>,
        name: &'static str,
        data: &FrameData,
    ) -> Result<()> {
        let targets = &self.targets;
        commands.upscale(
            name,
            &UpscalerInputs {
                color: targets.frame.hdr,
                depth: targets.frame.upscaler_depth,
                motion: targets.frame.motion,
                output: targets.resolved[(self.index & 1) as usize],
                size: data.size,
                jitter: [-data.jitter.x, -data.jitter.y],
                near: NEAR_PLANE,
                vertical_fov: 2.0 * data.tan_y.atan(),
                milliseconds: data.delta * 1000.0,
                reset: data.reset != 0,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mode_keeps_its_vendor_and_quality() {
        for vendor in VENDORS {
            for quality in [
                UpscalerQuality::Native,
                UpscalerQuality::Quality,
                UpscalerQuality::Balanced,
                UpscalerQuality::Performance,
            ] {
                let mode = Upscaler::new(vendor, quality);
                assert_eq!((mode.vendor(), mode.quality()), (Some(vendor), Some(quality)));
            }
        }
        assert_eq!(Upscaler::BuiltIn.vendor(), None);
    }
}
