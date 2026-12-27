use thrust_core::math::Vec3;

const EARTH: f32 = 6_360_000.0;
const ATMOSPHERE: f32 = 6_420_000.0;
pub(crate) const SUN_STRENGTH: f32 = 28.0;
const MOON_STRENGTH: f32 = 0.05;

#[derive(Clone, Copy, Debug, Default)]
pub struct Environment {
    pub hour: f32,
    pub cloud_cover: f32,
    pub rain: f32,
    pub wetness: f32,
    pub wind: f32,
    pub wind_heading: [f32; 2],
    pub mist: f32,
    pub aurora: f32,
    pub snow: f32,
    pub snowfall: f32,
    pub sun: Option<Vec3>,
    pub moon: Option<Vec3>,
    pub rainbow: f32,
    pub autumn: f32,
}

pub struct Sky {
    pub sun: Vec3,
    pub moon: Vec3,
    pub light: Vec3,
    pub light_color: Vec3,
    pub light_angle: f32,
    pub night: f32,
}

impl Environment {
    pub fn sky(&self) -> Sky {
        let angle = (self.hour - 6.0) / 24.0 * std::f32::consts::TAU;
        let sun = self.sun.unwrap_or_else(|| self.seasonal_sun(angle)).normalize();
        self.sky_toward(sun)
    }

    fn seasonal_sun(&self, angle: f32) -> Vec3 {
        let (high, east) = angle.sin_cos();
        let summer = Vec3::new(east, high * 0.82, high * 0.42 + 0.22).normalize();
        let october = Vec3::new(east * 0.978, high * 0.619 - 0.161, high * 0.757 + 0.132);
        let december = Vec3::new(east * 0.918, high * 0.581 - 0.307, high * 0.71 + 0.251);
        summer
            .lerp(october, self.autumn.clamp(0.0, 1.0))
            .lerp(december, self.snow.clamp(0.0, 1.0))
    }

    pub fn sky_toward(&self, sun: Vec3) -> Sky {
        let moon = self.moon.unwrap_or(Vec3::new(-0.48, 0.62, 0.42)).normalize();
        let night = smooth(0.06, -0.09, sun.y);
        let overcast = (1.0 - 0.96 * self.rain) * (1.0 - 0.8 * self.snowfall);
        let sunlight =
            overcast * transmittance(sun) * SUN_STRENGTH * smooth(-0.03, 0.02, sun.y) / std::f32::consts::PI;
        if sun.y > -0.03 {
            return Sky {
                sun,
                moon,
                light: sun,
                light_color: sunlight,
                light_angle: 0.009,
                night,
            };
        }
        let strength = overcast * MOON_STRENGTH * smooth(-0.05, -0.2, sun.y);
        let light_color = Vec3::new(0.7, 0.85, 1.1) * strength;
        Sky {
            sun,
            moon,
            light: moon,
            light_color,
            light_angle: 0.015,
            night,
        }
    }
}

fn smooth(from: f32, to: f32, value: f32) -> f32 {
    let t = ((value - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn transmittance(direction: Vec3) -> Vec3 {
    let origin = Vec3::new(0.0, EARTH + 50.0, 0.0);
    let direction = Vec3::new(direction.x, direction.y.max(0.004), direction.z).normalize();
    let along = origin.dot(direction);
    let end = -along + (along * along - origin.length_squared() + ATMOSPHERE * ATMOSPHERE).sqrt();
    let stride = end / 48.0;
    let mut depth = Vec3::ZERO;
    for step in 0..48 {
        let height = (origin + direction * (stride * (step as f32 + 0.5))).length() - EARTH;
        let ozone = (1.0 - (height - 25_000.0).abs() / 15_000.0).max(0.0);
        depth += Vec3::new((-height / 8000.0).exp(), (-height / 1200.0).exp(), ozone) * stride;
    }
    let rayleigh = Vec3::new(5.802e-6, 13.558e-6, 33.1e-6) * depth.x;
    let ozone = Vec3::new(0.65e-6, 1.881e-6, 0.085e-6) * depth.z;
    let mie = Vec3::splat(5.5e-6) * depth.y;
    (-(rayleigh + ozone + mie)).exp()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_winter_sun_is_low_and_the_day_is_short() {
        let sun = |hour, autumn, snow| {
            let environment = Environment {
                hour,
                autumn,
                snow,
                ..Environment::default()
            };
            environment.sky().sun.y.asin().to_degrees()
        };
        assert!(sun(12.0, 0.0, 0.0) > 50.0);
        assert!((25.0..30.0).contains(&sun(12.0, 1.0, 0.0)));
        assert!((14.0..18.0).contains(&sun(12.0, 0.0, 1.0)));
        assert!(sun(7.5, 0.0, 1.0) < 0.0 && sun(8.6, 0.0, 1.0) > 0.0 && sun(16.5, 0.0, 1.0) < 0.0);
    }

    #[test]
    fn noon_is_bright_and_sunset_is_red() {
        let noon = Environment {
            hour: 12.0,
            cloud_cover: 0.0,
            rain: 0.0,
            wetness: 0.0,
            wind: 0.5,
            wind_heading: [1.0, 0.0],
            mist: 0.0,
            ..Environment::default()
        }
        .sky();
        let sunset = Environment {
            hour: 18.0,
            cloud_cover: 0.0,
            rain: 0.0,
            wetness: 0.0,
            wind: 0.5,
            wind_heading: [1.0, 0.0],
            mist: 0.0,
            ..Environment::default()
        }
        .sky();
        assert!(noon.light_color.y > 4.0 && noon.night == 0.0);
        assert!(sunset.light_color.x > sunset.light_color.z * 3.0);
        let midnight = Environment {
            hour: 0.0,
            cloud_cover: 0.0,
            rain: 0.0,
            wetness: 0.0,
            wind: 0.5,
            wind_heading: [1.0, 0.0],
            mist: 0.0,
            ..Environment::default()
        }
        .sky();
        assert!(midnight.night == 1.0 && midnight.light.y > 0.0);
    }
}
