use crate::sun::SUN_STRENGTH;
use crate::{Environment, Sky};
use thrust_core::math::{DVec3, Quat, Vec3};
use thrust_core::world::Place;

pub const MOST_GLOBES: usize = 16;
pub const VACUUM_LIGHT: f32 = SUN_STRENGTH / std::f32::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ring {
    pub inner: f64,
    pub outer: f64,
    pub color: Vec3,
    pub cover: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Globe {
    pub place: Place,
    pub radius: f64,
    pub turn: Quat,
    pub colors: [Vec3; 2],
    pub bands: f32,
    pub clouds: f32,
    pub glow: Vec3,
    pub air: Vec3,
    pub air_depth: f64,
    pub ring: Option<Ring>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Space {
    pub globes: Vec<Globe>,
    pub star: usize,
    pub air: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct SeenGlobe {
    pub toward: DVec3,
    pub distance: f64,
    pub height: f64,
}

impl Default for Globe {
    fn default() -> Self {
        Self {
            place: Place::CENTER,
            radius: 1.0,
            turn: Quat::IDENTITY,
            colors: [Vec3::splat(0.5); 2],
            bands: 0.0,
            clouds: 0.0,
            glow: Vec3::ZERO,
            air: Vec3::ZERO,
            air_depth: 0.0,
            ring: None,
        }
    }
}

impl Globe {
    pub fn seen(&self, eye: Place) -> SeenGlobe {
        let way = self.place - eye;
        let distance = way.length();
        SeenGlobe {
            toward: way.normalize_or(DVec3::NEG_Y),
            distance,
            height: (distance - self.radius).max(self.radius * 1e-9),
        }
    }

    pub fn pull(&self, place: Place, at_surface: f64) -> Vec3 {
        let seen = self.seen(place);
        let share = self.radius / seen.distance.max(self.radius);
        (seen.toward * (at_surface * share * share)).as_vec3()
    }

    pub fn angle(&self, eye: Place) -> f64 {
        let seen = self.seen(eye);
        (self.radius / (self.radius + seen.height)).asin()
    }
}

impl Space {
    pub fn toward_star(&self, eye: Place) -> DVec3 {
        self.globes
            .get(self.star)
            .map_or(DVec3::Y, |star| star.seen(eye).toward)
    }

    pub fn sunlight(&self, eye: Place) -> f32 {
        let Some(star) = self.globes.get(self.star) else {
            return 0.0;
        };
        let (sun, wide) = (star.seen(eye), star.angle(eye));
        let others = self.globes.iter().enumerate();
        let others = others.filter(|(index, _)| *index != self.star);
        let shares = others.map(|(_, globe)| {
            let (seen, angle) = (globe.seen(eye), globe.angle(eye));
            if seen.distance > sun.distance {
                return 1.0;
            }
            let apart = seen
                .toward
                .cross(sun.toward)
                .length()
                .atan2(seen.toward.dot(sun.toward));
            let hidden = ((angle + wide - apart) / (2.0 * wide.min(angle))).clamp(0.0, 1.0);
            1.0 - hidden * (angle / wide).powi(2).min(1.0)
        });
        shares.product::<f64>() as f32
    }

    pub fn sky(&self, environment: &Environment, eye: Place) -> Sky {
        let sun = self.toward_star(eye).as_vec3();
        let ground = environment.sky_toward(sun);
        let below = if ground.light == sun {
            ground.light_color
        } else {
            Vec3::ZERO
        };
        let wide = self
            .globes
            .get(self.star)
            .map_or(0.009, |star| star.angle(eye) as f32 * 2.0);
        Sky {
            sun,
            moon: Vec3::NEG_Y,
            light: sun,
            light_color: Vec3::splat(VACUUM_LIGHT).lerp(below, self.air) * self.sunlight(eye),
            light_angle: wide.clamp(0.0001, 0.2),
            night: ground.night * self.air,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_core::math::dvec3;

    const AU: f64 = 1.495_978_707e11;

    fn space(moon: DVec3) -> Space {
        let globe = |place, radius| Globe {
            place: Place::meters(place),
            radius,
            ..Globe::default()
        };
        Space {
            globes: vec![
                globe(DVec3::ZERO, 6.957e8),
                globe(DVec3::X * AU, 6.371e6),
                globe(DVec3::X * AU + moon, 1.7374e6),
            ],
            star: 0,
            air: 0.0,
        }
    }

    #[test]
    fn a_moon_covers_the_sun_only_where_its_shadow_falls() {
        let near = space(DVec3::X * -3.6e8);
        let day = Place::meters(dvec3(AU - 6.371e6 - 2.0, 0.0, 0.0));
        assert!(near.sunlight(day) < 0.01);
        assert!(near.sunlight(day + dvec3(0.0, 5.0e6, 0.0)) > 0.99);
        let night = Place::meters(dvec3(AU + 6.371e6 + 2.0, 0.0, 0.0));
        assert_eq!(near.sunlight(night), 0.0);
        let far = space(DVec3::X * 3.6e8);
        assert_eq!(far.sunlight(day), 1.0);
    }

    #[test]
    fn heights_stay_exact_beside_a_huge_globe_at_the_edge_of_the_system() {
        let neptune = Globe {
            place: Place::meters(dvec3(30.07 * AU, 3.0e9, -5.0e10)),
            radius: 2.4622e7,
            ..Globe::default()
        };
        for height in [1.8, 1000.0, 4.0e5] {
            let eye = neptune.place + DVec3::Y * (neptune.radius + height);
            assert!((neptune.seen(eye).height - height).abs() < 1e-3);
            let pull = neptune.pull(eye, 11.15);
            assert!((pull - Vec3::Y * -11.15).length() < 0.4);
        }
    }
}
