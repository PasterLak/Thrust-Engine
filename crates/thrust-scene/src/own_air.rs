use crate::sun::Sky;
use thrust_core::math::Vec3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OwnAir {
    pub color: Vec3,
    pub density: f32,
    pub haze: f32,
    pub ambient: Vec3,
    pub light_direction: Vec3,
    pub light_color: Vec3,
    pub light_angle: f32,
    pub exposure: f32,
}

impl Default for OwnAir {
    fn default() -> Self {
        Self {
            color: Vec3::splat(0.01),
            density: 0.002,
            haze: 0.0,
            ambient: Vec3::splat(0.05),
            light_direction: Vec3::Y,
            light_color: Vec3::ZERO,
            light_angle: 0.009,
            exposure: 1.0,
        }
    }
}

impl OwnAir {
    #[must_use]
    pub fn held(self) -> Self {
        let number = |value: f32, most: f32| {
            if value.is_finite() {
                value.clamp(0.0, most)
            } else {
                0.0
            }
        };
        let color = |value: Vec3| {
            if value.is_finite() {
                value.max(Vec3::ZERO)
            } else {
                Vec3::ZERO
            }
        };
        Self {
            color: color(self.color),
            density: number(self.density, 1.0),
            haze: number(self.haze, 1.0),
            ambient: color(self.ambient),
            light_direction: self.light_direction.try_normalize().unwrap_or(Vec3::Y),
            light_color: color(self.light_color),
            light_angle: number(self.light_angle, 0.5),
            exposure: number(self.exposure, 64.0).max(1e-3),
        }
    }

    pub fn sky(&self) -> Sky {
        Sky {
            sun: self.light_direction,
            moon: Vec3::NEG_Y,
            light: self.light_direction,
            light_color: self.light_color,
            light_angle: self.light_angle,
            night: 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_numbers_never_reach_the_picture() {
        let air = OwnAir {
            color: Vec3::new(-1.0, 0.5, 0.0),
            density: f32::NAN,
            light_direction: Vec3::ZERO,
            exposure: 0.0,
            ..OwnAir::default()
        };
        let held = air.held();
        assert_eq!(held.color, Vec3::new(0.0, 0.5, 0.0));
        assert_eq!((held.density, held.light_direction), (0.0, Vec3::Y));
        assert!(held.exposure > 0.0);
        assert_eq!(OwnAir::default().held(), OwnAir::default());
    }
}
