use glam::{DVec3, I64Vec3, Vec3};
use std::ops::{Add, AddAssign, Sub};

pub const CELL: f64 = 1024.0;
pub const FARTHEST: f32 = 1024.0;
const PATTERN: i64 = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    cell: I64Vec3,
    offset: Vec3,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shift(pub I64Vec3);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Origin(pub I64Vec3);

fn folded(cell: i64, value: f64) -> (i64, f32) {
    let whole = (value / CELL).floor();
    let rest = (value - whole * CELL) as f32;
    let cell = cell.saturating_add(whole as i64);
    if f64::from(rest) >= CELL {
        (cell.saturating_add(1), 0.0)
    } else {
        (cell, rest)
    }
}

impl Place {
    pub const CENTER: Self = Self {
        cell: I64Vec3::ZERO,
        offset: Vec3::ZERO,
    };

    pub fn new(cell: I64Vec3, offset: DVec3) -> Self {
        let mut place = Self::CENTER;
        for axis in 0..3 {
            (place.cell[axis], place.offset[axis]) = folded(cell[axis], offset[axis]);
        }
        place
    }

    pub fn meters(offset: DVec3) -> Self {
        Self::new(I64Vec3::ZERO, offset)
    }

    pub fn cell(self) -> I64Vec3 {
        self.cell
    }

    pub fn offset(self) -> Vec3 {
        self.offset
    }
}

impl Add<DVec3> for Place {
    type Output = Self;

    fn add(self, way: DVec3) -> Self {
        Self::new(self.cell, self.offset.as_dvec3() + way)
    }
}

impl Add<Vec3> for Place {
    type Output = Self;

    fn add(self, way: Vec3) -> Self {
        self + way.as_dvec3()
    }
}

impl AddAssign<Vec3> for Place {
    fn add_assign(&mut self, way: Vec3) {
        *self = *self + way;
    }
}

impl AddAssign<DVec3> for Place {
    fn add_assign(&mut self, way: DVec3) {
        *self = *self + way;
    }
}

impl Sub for Place {
    type Output = DVec3;

    fn sub(self, from: Self) -> DVec3 {
        let cells = self.cell.saturating_sub(from.cell).as_dvec3();
        cells * CELL + (self.offset.as_dvec3() - from.offset.as_dvec3())
    }
}

impl Shift {
    pub fn meters(self) -> Vec3 {
        (self.0.as_dvec3() * CELL).as_vec3()
    }

    pub fn is_none(self) -> bool {
        self.0 == I64Vec3::ZERO
    }
}

impl Origin {
    pub fn near(place: Place) -> Self {
        Self(place.cell)
    }

    pub fn place(self, local: Vec3) -> Place {
        Place::new(self.0, local.as_dvec3())
    }

    pub fn way(self, place: Place) -> DVec3 {
        place - Place::new(self.0, DVec3::ZERO)
    }

    pub fn local(self, place: Place) -> Vec3 {
        self.way(place).as_vec3()
    }

    pub fn anchor(self) -> Vec3 {
        let cells = [0, 1, 2]
            .map(|axis| ((self.0[axis].rem_euclid(2 * PATTERN) + PATTERN) % (2 * PATTERN) - PATTERN) as f32);
        Vec3::from_array(cells) * CELL as f32
    }

    pub fn moved(self, shift: Shift) -> Self {
        Self(self.0.saturating_add(shift.0))
    }

    pub fn follow(&mut self, eye: Vec3) -> Option<Shift> {
        (eye.abs().max_element() > FARTHEST).then(|| {
            let shift = Shift((eye.as_dvec3() / CELL).round().as_i64vec3());
            *self = self.moved(shift);
            shift
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Random;
    use glam::{dvec3, i64vec3, vec3};

    const UNIT: f64 = 1.0 / 16384.0;

    fn units(place: Place) -> [i128; 3] {
        [0, 1, 2].map(|axis| {
            let inside = f64::from(place.offset[axis]) / UNIT;
            assert!((0.0..CELL / UNIT).contains(&inside));
            i128::from(place.cell[axis]) * (CELL / UNIT) as i128 + inside.round() as i128
        })
    }

    #[test]
    fn sums_and_differences_match_whole_numbers_at_any_distance() {
        let mut random = Random::new(7);
        let mut any = |size: f64| ((f64::from(random.unit()) - 0.5) * size).round();
        for reach in [1.0, 1e3, 1e9, 1e14] {
            for _ in 0..2000 {
                let cell = i64vec3(any(reach) as i64, any(reach) as i64, any(reach) as i64);
                let start = Place::new(cell, dvec3(any(1e7), any(1e7), any(1e7)) * UNIT);
                let way = dvec3(any(1e8), any(1e8), any(1e8)) * UNIT;
                let end = start + way;
                let (from, to) = (units(start), units(end));
                for axis in 0..3 {
                    assert_eq!(to[axis] - from[axis], (way[axis] / UNIT) as i128);
                }
                assert_eq!(end - start, way);
                assert_eq!(start - end, -way);
            }
        }
    }

    #[test]
    fn patterns_go_on_around_the_center() {
        let anchor = |cell| Origin(i64vec3(cell, 0, -cell)).anchor();
        for cell in -15..15 {
            assert_eq!(anchor(cell), vec3(cell as f32, 0.0, -cell as f32) * 1024.0);
        }
        assert_eq!(anchor(32), Vec3::ZERO);
        assert_eq!(anchor(1 << 40), Vec3::ZERO);
    }

    #[test]
    fn a_step_just_below_a_border_stays_in_a_cell() {
        let place = Place::CENTER + vec3(-1e-9, 0.0, 1024.0);
        assert_eq!(place.cell(), i64vec3(0, 0, 1));
        assert_eq!(place.offset(), Vec3::ZERO);
    }

    #[test]
    fn an_origin_follows_the_eye_without_moving_the_world() {
        let neptune = Place::meters(dvec3(4.5e12, -3.0e11, 7.0e8));
        let mut origin = Origin::near(neptune);
        let mut eye = origin.local(neptune);
        let thing = origin.place(eye + vec3(2.0, 1.0, -3.0));
        let mut shifts = 0;
        for _ in 0..100 {
            eye += vec3(500.0, 0.0, -250.0);
            let place = origin.place(eye);
            let before = origin.local(thing) - eye;
            if let Some(shift) = origin.follow(eye) {
                eye -= shift.meters();
                shifts += 1;
                assert!(eye.abs().max_element() <= CELL as f32 * 0.5 + 0.1);
            }
            assert_eq!(origin.place(eye), place);
            assert!((origin.local(thing) - eye).distance(before) < 0.01);
        }
        assert!(shifts > 5);
    }
}
