use super::Cloth;
use thrust_core::math::Vec3;

const STRETCH: f32 = 1.03;
const ROUNDS: usize = 4;

impl Cloth {
    fn apart(&self, one: usize, other: usize) -> f32 {
        let [columns, rows] = self.desc.cells;
        let stride = columns + 1;
        let across = (one % stride).abs_diff(other % stride) as f32 * self.desc.size.x / columns as f32;
        let down = (one / stride).abs_diff(other / stride) as f32 * self.desc.size.y / rows as f32;
        across.hypot(down) * STRETCH
    }

    pub fn slack(&self, held: &[(usize, Vec3)]) -> Vec3 {
        let mut shift = Vec3::ZERO;
        let others = || {
            self.pins
                .iter()
                .filter(|pin| held.iter().all(|(index, _)| *index != pin.index))
        };
        for _ in 0..ROUNDS {
            for (index, goal) in held {
                for pin in others() {
                    let out = *goal + shift - pin.goal;
                    let limit = self.apart(*index, pin.index);
                    shift -= out - out.clamp_length_max(limit);
                }
            }
        }
        shift
    }

    pub(super) fn hold_together(&mut self) {
        let stride = self.desc.cells[0] + 1;
        for pin in 0..self.pins.len() {
            let (index, near) = (self.pins[pin].index, |other: usize, index: usize| {
                (other % stride).abs_diff(index % stride) + (other / stride).abs_diff(index / stride) < 3
            });
            if self.pins[..pin].iter().any(|other| near(other.index, index)) {
                continue;
            }
            let hold = self.positions[index];
            for particle in 0..self.positions.len() {
                if self.free[particle] == 0.0 {
                    continue;
                }
                let out = self.positions[particle] - hold;
                let limit = self.apart(index, particle);
                let squared = out.length_squared();
                if squared > limit * limit {
                    self.positions[particle] = hold + out * (limit / squared.sqrt());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Cloth, ClothDesc, Wind};
    use thrust_core::math::{Vec3, vec2, vec3};

    #[test]
    fn a_pulled_sheet_has_a_greatest_length() {
        let mut cloth = Cloth::new(ClothDesc {
            cells: [20, 20],
            size: vec2(1.0, 1.0),
            mass_per_area: 0.2,
            bend_compliance: 0.4,
            hoist: Vec3::ZERO,
            edge: Vec3::Z,
            fly: Vec3::X,
            pole_radius: 0.0,
        });
        cloth.loosen();
        cloth.pin(0, Some(Vec3::ZERO));
        let calm = Wind {
            velocity: Vec3::ZERO,
            turbulence: 0.0,
        };
        for frame in 0..270 {
            let goal = vec3(1.0 + frame as f32 * 0.01, 0.0, 0.0);
            let slack = cloth.slack(&[(20, goal)]);
            cloth.pin(20, Some(goal + slack));
            cloth.advance(1.0 / 90.0, calm);
            let length = cloth.positions()[20].length();
            assert!(length < 1.04, "{length}");
            for pair in cloth.positions()[..21].windows(2) {
                let link = pair[0].distance(pair[1]);
                assert!(link < 0.08, "{frame}: {link}");
            }
        }
        assert!(cloth.positions()[20].x > 1.0);
    }
}
