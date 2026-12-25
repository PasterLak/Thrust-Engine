#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Upscaler {
    #[default]
    BuiltIn,
    DlssNative,
    DlssQuality,
    DlssBalanced,
    DlssPerformance,
    FsrNative,
    FsrQuality,
    FsrBalanced,
    FsrPerformance,
    XessNative,
    XessQuality,
    XessBalanced,
    XessPerformance,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u32)]
pub enum PictureFilter {
    #[default]
    Natural,
    Vivid,
    Warm,
    Cold,
    Cinematic,
    Film,
    Dream,
    Sepia,
    Noir,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Settings {
    pub upscaler: Upscaler,
    pub ray_reconstruction: bool,
    pub resampling: bool,
    pub kept_bounce: bool,
    pub scale: Option<f32>,
    pub volumetric_light: bool,
    pub traced_reflections: bool,
    pub global_illumination: u32,
    pub contact_occlusion: bool,
    pub edge_smoothing: bool,
    pub fog: f32,
    pub relief: bool,
    pub lens_flare: bool,
    pub brightness: f32,
    pub neural: Option<f32>,
    pub neural_strength: f32,
    pub neural_style: u32,
    pub filter: PictureFilter,
    pub filter_strength: f32,
    pub anisotropy: u32,
    pub sharpness: f32,
    pub texture_budget: u32,
    pub raster: bool,
    pub motion_blur: f32,
    pub depth_of_field: f32,
    pub paper_white: Option<f32>,
    pub foveation: Option<f32>,
    pub shared_light: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            upscaler: Upscaler::BuiltIn,
            ray_reconstruction: false,
            resampling: false,
            kept_bounce: false,
            scale: None,
            volumetric_light: true,
            traced_reflections: true,
            global_illumination: 1,
            contact_occlusion: true,
            edge_smoothing: true,
            fog: 1.0,
            relief: true,
            lens_flare: true,
            brightness: 1.0,
            neural: None,
            neural_strength: 1.0,
            neural_style: 1,
            filter: PictureFilter::Natural,
            filter_strength: 1.0,
            anisotropy: 16,
            sharpness: 0.6,
            texture_budget: 256,
            raster: true,
            motion_blur: 0.0,
            depth_of_field: 0.0,
            paper_white: None,
            foveation: None,
            shared_light: true,
        }
    }
}

impl Settings {
    pub(crate) fn sampler(&self) -> u32 {
        match self.anisotropy {
            0 | 1 => 0,
            ratio => ratio.min(16).ilog2() + 1,
        }
    }

    pub(crate) fn features(&self) -> u32 {
        [
            self.volumetric_light,
            self.traced_reflections,
            self.global_illumination > 0,
            self.relief,
            self.lens_flare,
            self.contact_occlusion,
            self.edge_smoothing,
            self.global_illumination > 1,
        ]
        .iter()
        .enumerate()
        .map(|(bit, enabled)| u32::from(*enabled) << bit)
        .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anisotropy_selects_a_sampler() {
        let sampler = |anisotropy| {
            Settings {
                anisotropy,
                ..Settings::default()
            }
            .sampler()
        };
        assert_eq!([0, 2, 4, 8, 16, 64].map(sampler), [0, 2, 3, 4, 5, 5]);
    }
}
