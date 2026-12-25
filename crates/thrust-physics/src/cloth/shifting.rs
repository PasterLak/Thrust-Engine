use super::Cloth;
use thrust_core::world::Shift;

impl Cloth {
    pub fn shift(&mut self, shift: Shift) {
        let way = shift.meters();
        let lists = [
            &mut self.positions,
            &mut self.previous,
            &mut self.samples,
            &mut self.rest.places,
        ];
        for place in lists.into_iter().flatten() {
            *place -= way;
        }
        for place in &mut self.outside {
            *place -= way.extend(0.0);
        }
        for pin in &mut self.pins {
            pin.from -= way;
            pin.goal -= way;
        }
        for touch in &mut self.touches {
            touch.place -= way;
        }
        self.desc.hoist -= way;
    }
}

#[cfg(test)]
mod tests {
    use crate::{Cloth, ClothDesc, Wind};
    use thrust_core::math::{I64Vec3, Vec3, vec2};
    use thrust_core::world::Shift;

    #[test]
    fn hanging_cloth_does_not_feel_a_shift() {
        let make = || {
            Cloth::new(ClothDesc {
                cells: [12, 8],
                size: vec2(1.2, 0.8),
                mass_per_area: 0.2,
                bend_compliance: 0.01,
                hoist: Vec3::new(512.0, 2.0, -512.0),
                edge: -Vec3::Y,
                fly: Vec3::X,
                pole_radius: 0.0,
            })
        };
        let calm = Wind {
            velocity: Vec3::ZERO,
            turbulence: 0.0,
        };
        let (mut cloth, mut other) = (make(), make());
        let shift = Shift(I64Vec3::new(1, 0, -1));
        cloth.shift(shift);
        cloth.advance(1.0 / 60.0, calm);
        other.advance(1.0 / 60.0, calm);
        for (place, still) in cloth.positions().iter().zip(other.positions()) {
            assert!((*place + shift.meters()).distance(*still) < 0.003);
        }
    }
}
