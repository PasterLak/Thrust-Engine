use thrust_core::math::{Mat4, Vec3, vec3};

const WARMING: f32 = 0.35;
const TINTING: f32 = 0.25;
const THICKEST_AIR: f32 = 0.02;
const LARGEST_SUN: f32 = 0.2;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Effects {
    pub exposure: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub warmth: f32,
    pub tint: f32,
    pub vignette: f32,
    pub occlusion: f32,
    pub shafts: f32,
    pub sun_radius: f32,
    pub motion_blur: f32,
    pub panini: f32,
}

impl Default for Effects {
    fn default() -> Self {
        Self {
            exposure: 1.0,
            contrast: 1.0,
            saturation: 1.0,
            warmth: 0.0,
            tint: 0.0,
            vignette: 1.0,
            occlusion: 0.0,
            shafts: 0.0,
            sun_radius: 0.0,
            motion_blur: 0.0,
            panini: 0.0,
        }
    }
}

impl Effects {
    pub(crate) fn checked(self) -> Self {
        let plain = Self::default();
        let held = |value: f32, otherwise: f32, low: f32, high: f32| {
            if value.is_finite() {
                value.clamp(low, high)
            } else {
                otherwise
            }
        };
        Self {
            exposure: held(self.exposure, plain.exposure, 0.0, 64.0),
            contrast: held(self.contrast, plain.contrast, 0.0, 4.0),
            saturation: held(self.saturation, plain.saturation, 0.0, 4.0),
            warmth: held(self.warmth, plain.warmth, -1.0, 1.0),
            tint: held(self.tint, plain.tint, -1.0, 1.0),
            vignette: held(self.vignette, plain.vignette, 0.0, 4.0),
            occlusion: held(self.occlusion, plain.occlusion, 0.0, 2.0),
            shafts: held(self.shafts, plain.shafts, 0.0, 1.0),
            sun_radius: held(self.sun_radius, plain.sun_radius, 0.0, LARGEST_SUN),
            motion_blur: held(self.motion_blur, plain.motion_blur, 0.0, 1.0),
            panini: held(self.panini, plain.panini, 0.0, 1.0),
        }
    }

    pub(crate) fn gain(&self) -> Vec3 {
        let gain = vec3(
            (self.warmth * WARMING).exp2(),
            (-self.tint * TINTING).exp2(),
            (-self.warmth * WARMING).exp2(),
        );
        gain / crate::sky::luminance(gain)
    }

    pub(crate) fn air(&self) -> f32 {
        self.shafts * self.shafts * THICKEST_AIR
    }

    pub(crate) fn grades(&self) -> bool {
        self.contrast != 1.0 || self.saturation != 1.0
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Looks {
    pub effects: Effects,
    pub backdrop: [f32; 4],
    pub before: Mat4,
    pub moved: Vec3,
    pub bend: [f32; 4],
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_effects_change_nothing() {
        let plain = Effects::default();
        assert!((plain.gain() - Vec3::ONE).abs().max_element() < 1e-5);
        assert_eq!(plain.checked(), plain);
        assert!(!plain.grades());
        assert_eq!(plain.air(), 0.0);
    }

    #[test]
    fn wild_values_are_held() {
        let wild = Effects {
            exposure: f32::NAN,
            contrast: -3.0,
            sun_radius: 9.0,
            ..Effects::default()
        };
        let held = wild.checked();
        assert_eq!((held.exposure, held.contrast), (1.0, 0.0));
        assert_eq!(held.sun_radius, LARGEST_SUN);
    }
}
