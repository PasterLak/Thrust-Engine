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
    Photo,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Shadows {
    None,
    #[default]
    Mapped,
    Traced,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Lighting {
    #[default]
    Traced,
    Direct {
        shadows: Shadows,
    },
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Settings {
    pub lighting: Lighting,
    pub upscaler: Upscaler,
    pub ray_reconstruction: bool,
    pub resampling: bool,
    pub kept_bounce: bool,
    pub scale: Option<f32>,
    pub volumetric_light: bool,
    pub traced_reflections: bool,
    pub global_illumination: u32,
    pub shared_bounce: bool,
    pub lean: bool,
    pub sky_rate: Option<f32>,
    pub sea_rate: Option<f32>,
    pub contact_occlusion: bool,
    pub edge_smoothing: bool,
    pub fog: f32,
    pub relief: bool,
    pub lens_flare: bool,
    pub brightness: f32,
    pub fill: f32,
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
    pub generate_frames: bool,
    pub panini: f32,
}

const SIMPLE_SKY_RATE: f32 = 15.0;
const SIMPLE_SEA_RATE: f32 = 60.0;
const SIMPLE_ANISOTROPY: u32 = 4;

impl Default for Settings {
    fn default() -> Self {
        Self {
            lighting: Lighting::Traced,
            upscaler: Upscaler::BuiltIn,
            ray_reconstruction: false,
            resampling: false,
            kept_bounce: false,
            scale: None,
            volumetric_light: true,
            traced_reflections: true,
            global_illumination: 1,
            shared_bounce: false,
            lean: false,
            sky_rate: None,
            sea_rate: None,
            contact_occlusion: true,
            edge_smoothing: true,
            fog: 1.0,
            relief: true,
            lens_flare: true,
            brightness: 1.0,
            fill: 0.0,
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
            generate_frames: false,
            panini: 0.0,
        }
    }
}

impl Settings {
    pub fn simple() -> Self {
        Self {
            lighting: Lighting::Direct {
                shadows: Shadows::Mapped,
            },
            volumetric_light: false,
            traced_reflections: false,
            global_illumination: 0,
            sky_rate: Some(SIMPLE_SKY_RATE),
            sea_rate: Some(SIMPLE_SEA_RATE),
            edge_smoothing: false,
            anisotropy: SIMPLE_ANISOTROPY,
            ..Self::default()
        }
    }

    pub fn without_rays(self) -> Self {
        let lighting = match self.lighting {
            Lighting::Direct {
                shadows: Shadows::None,
            } => self.lighting,
            _ => Lighting::Direct {
                shadows: Shadows::Mapped,
            },
        };
        Self {
            lighting,
            raster: true,
            traced_reflections: false,
            ray_reconstruction: false,
            ..self
        }
    }

    pub(crate) fn maps_shadows(&self) -> bool {
        let shadows = Shadows::Mapped;
        self.lighting == Lighting::Direct { shadows }
    }

    pub(crate) fn traces_shadows(&self) -> bool {
        let shadows = Shadows::Traced;
        self.lighting == Lighting::Direct { shadows }
    }

    pub fn uses_rays(&self) -> bool {
        self.lighting == Lighting::Traced || self.traced_reflections || self.traces_shadows()
    }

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
    fn the_simple_preset_needs_no_rays() {
        assert!(Settings::default().uses_rays());
        assert!(!Settings::simple().uses_rays());
    }

    #[test]
    fn single_effects_bring_rays_to_direct_light() {
        let mirrors = Settings {
            traced_reflections: true,
            ..Settings::simple()
        };
        let shadows = Shadows::Traced;
        let sharp = Settings {
            lighting: Lighting::Direct { shadows },
            ..Settings::simple()
        };
        assert!(mirrors.uses_rays() && mirrors.maps_shadows());
        assert!(sharp.uses_rays() && !sharp.maps_shadows());
    }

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
