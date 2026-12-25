use super::{GroundLook, Relief};
use thrust_core::math::{DVec3, I64Vec3, Vec3};

const LAND_OCTAVES: u32 = 7;
const SNOW_FROM: f64 = 0.45;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rough {
    pub radius: f64,
    pub seed: u64,
    pub land: f64,
    pub mountains: f64,
    pub mountain_width: f64,
    pub hills: f64,
    pub sea: bool,
    pub low: Vec3,
    pub high: Vec3,
    pub rock: Vec3,
    pub peak: Vec3,
    pub water: Vec3,
}

const DRY: f64 = 0.001;

fn corner(cell: I64Vec3, seed: u64) -> f64 {
    let mut value = seed
        ^ (cell.x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (cell.y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ (cell.z as u64).wrapping_mul(0x1656_67B1_9E37_79F9);
    value = (value ^ (value >> 32)).wrapping_mul(0xD6E8_FEB8_6659_FD93);
    value ^= value >> 32;
    (value & 0xFFFF_FFFF) as f64 / 2_147_483_648.0 - 1.0
}

fn noise(place: DVec3, seed: u64) -> f64 {
    let floor = place.floor();
    let part = place - floor;
    let cell = floor.as_i64vec3();
    let ease = part * part * part * (part * (part * 6.0 - 15.0) + 10.0);
    let at = |x, y, z| corner(cell + I64Vec3::new(x, y, z), seed);
    let mix = |a: f64, b: f64, share: f64| a + (b - a) * share;
    let row = |y, z| mix(at(0, y, z), at(1, y, z), ease.x);
    let side = |z| mix(row(0, z), row(1, z), ease.y);
    mix(side(0), side(1), ease.z)
}

fn step(from: f64, to: f64, value: f64) -> f64 {
    let share = ((value - from) / (to - from)).clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

impl Rough {
    fn sum(&self, place: DVec3, mut wide: f64, cell: f64, most: u32, seed: u64, ridged: bool) -> f64 {
        let (mut sum, mut share, mut carried) = (0.0, 0.5, 1.0);
        for octave in 0..u64::from(most) {
            let fade = step(1.5, 4.0, wide / cell);
            if fade <= 0.0 {
                break;
            }
            let value = noise(place / wide + octave as f64 * 17.3, self.seed ^ (seed + octave));
            if ridged {
                let edge = (1.0 - value.abs() * 1.6).max(0.0);
                let edge = edge * edge * carried;
                carried = (edge * 2.0).clamp(0.3, 1.0);
                sum += (0.3 + (edge - 0.3) * fade) * share;
            } else {
                sum += value * share * fade;
            }
            wide *= 0.49;
            share *= if ridged { 0.52 } else { 0.5 };
        }
        sum
    }
}

impl Relief for Rough {
    fn height(&self, direction: DVec3, cell: f64) -> f64 {
        let place = direction * self.radius;
        let land = self.sum(place, self.radius * 0.8, cell, LAND_OCTAVES, 100, false) + 0.04;
        if self.sea && land < -0.02 {
            return 0.0;
        }
        let shore = if self.sea { step(0.0, 0.12, land) } else { 1.0 };
        let chains = noise(direction * 4.3, self.seed ^ 77) + noise(direction * 9.1, self.seed ^ 78) * 0.5;
        let chains = step(-0.1, 0.55, chains) * shore;
        let mut height = land * self.land;
        if chains > 0.0 {
            height += chains * self.mountains * self.sum(place, self.mountain_width, cell, 24, 200, true);
        }
        let hills = self.sum(place, 3500.0, cell, 16, 300, false);
        height += (hills + 0.25) * self.hills * (0.15 + 0.85 * shore);
        if self.sea {
            height.max(0.0)
        } else {
            height + self.land
        }
    }

    fn look(&self, direction: DVec3, height: f64, level: f64) -> GroundLook {
        if self.sea && height < DRY {
            return GroundLook {
                color: self.water,
                water: 1.0,
            };
        }
        let place = direction * self.radius;
        let patchy = noise(place / 90_000.0, self.seed ^ 5) + noise(place / 1300.0, self.seed ^ 6) * 0.5;
        let share = height / self.highest() + patchy * 0.07;
        let mut color = self.low.lerp(self.high, step(-0.5, 0.6, patchy) as f32);
        color = color.lerp(
            self.rock,
            step(0.1, 0.3, share).max(step(0.9, 0.72, level)) as f32,
        );
        if self.sea {
            let cold = direction.y.abs() * 0.6 - 0.32;
            let snow = step(SNOW_FROM - 0.12, SNOW_FROM, share + cold.max(0.0) * 1.6);
            color = color.lerp(self.peak, (snow * step(0.6, 0.8, level)) as f32);
            let sand = step(14.0, 3.0, height + patchy * 4.0);
            color = color.lerp(Vec3::new(0.42, 0.35, 0.22), sand as f32);
        } else {
            color = color.lerp(self.peak, step(0.35, 0.8, share) as f32);
        }
        GroundLook { color, water: 0.0 }
    }

    fn highest(&self) -> f64 {
        self.land * 2.0 + self.mountains + self.hills
    }
}

impl Rough {
    pub fn earth(radius: f64, seed: u64) -> Self {
        Self {
            radius,
            seed,
            land: 2200.0,
            mountains: 7000.0,
            mountain_width: 42_000.0,
            hills: 420.0,
            sea: true,
            low: Vec3::new(0.04, 0.078, 0.02),
            high: Vec3::new(0.12, 0.125, 0.045),
            rock: Vec3::new(0.15, 0.135, 0.12),
            peak: Vec3::new(0.78, 0.8, 0.84),
            water: Vec3::new(0.008, 0.03, 0.06),
        }
    }

    pub fn moon(radius: f64, seed: u64) -> Self {
        Self {
            radius,
            seed,
            land: 1800.0,
            mountains: 4500.0,
            mountain_width: 45_000.0,
            hills: 300.0,
            sea: false,
            low: Vec3::new(0.16, 0.156, 0.15),
            high: Vec3::new(0.25, 0.245, 0.235),
            rock: Vec3::new(0.2, 0.195, 0.187),
            peak: Vec3::new(0.32, 0.315, 0.305),
            water: Vec3::ZERO,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_calm_sea_has_no_sand() {
        let earth = Rough::earth(6.371e6, 11);
        for height in [0.0, 1.0e-9, -1.0e-9] {
            assert_eq!(earth.look(DVec3::Y, height, 1.0).water, 1.0);
        }
        assert_eq!(earth.look(DVec3::Y, 0.5, 1.0).water, 0.0);
    }
}
