use crate::cascades::Eye;
use thrust_core::math::Vec3;

pub const FACES: usize = 6;

#[derive(Default)]
pub(crate) struct Probe {
    places: [Option<Vec3>; FACES],
    turn: usize,
}

impl Probe {
    pub fn forget(&mut self) {
        self.places = [None; FACES];
    }

    pub fn shift(&mut self, way: Vec3) {
        for place in self.places.iter_mut().flatten() {
            *place -= way;
        }
    }

    pub fn is_ready(&self) -> bool {
        self.places.iter().all(Option::is_some)
    }

    pub fn next(&mut self, head: Vec3) -> (usize, Eye) {
        let missing = self.places.iter().position(Option::is_none);
        let face = missing.unwrap_or(self.turn);
        self.turn = (face + 1) % FACES;
        self.places[face] = Some(head);
        (face, Eye::face(head, face, 1.0))
    }

    pub fn data(&self, side: u32) -> [[f32; 4]; FACES] {
        self.places
            .map(|place| place.unwrap_or(Vec3::ZERO).extend(side as f32).to_array())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_faces_come_first_and_then_all_in_turn() {
        let mut probe = Probe::default();
        for face in 0..FACES {
            assert!(!probe.is_ready());
            assert_eq!(probe.next(Vec3::ZERO).0, face);
        }
        assert!(probe.is_ready());
        assert_eq!([probe.next(Vec3::X).0, probe.next(Vec3::X).0], [0, 1]);
        probe.forget();
        assert_eq!(probe.next(Vec3::X).0, 0);
    }
}
