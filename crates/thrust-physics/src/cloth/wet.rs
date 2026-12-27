use super::{Cloth, SUBSTEP};
use crate::rigid::RigidBodies;
use std::sync::atomic::{AtomicU64, Ordering};
use thrust_core::math::Vec3;

#[derive(Clone)]
pub(super) struct Wet {
    key: u64,
    pulls: Vec<Vec3>,
    light: Vec<f32>,
    pub stirred: bool,
}

impl Wet {
    pub fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self {
            key: NEXT.fetch_add(1, Ordering::Relaxed),
            pulls: Vec::new(),
            light: Vec::new(),
            stirred: false,
        }
    }

    pub fn speed(&self, index: usize, speed: Vec3, [blown, pulled]: [Vec3; 2]) -> Vec3 {
        match self.light.get(index) {
            Some(light) => speed + (blown + pulled) * *light + self.pulls[index] * SUBSTEP,
            None => speed + blown + pulled,
        }
    }
}

impl Cloth {
    pub(super) fn get_wet(&mut self, bodies: &mut RigidBodies) {
        if !bodies.has_water() {
            return;
        }
        let count = self.positions.len();
        self.wet.pulls.resize(count, Vec3::ZERO);
        self.wet.light.resize(count, 1.0);
        let Wet {
            key, pulls, light, ..
        } = &mut self.wet;
        let stirred = bodies.soak(*key, 1.0 / self.inverse_mass, pulls, light);
        self.wet.stirred = stirred;
    }

    pub(super) fn leave_water(&mut self, bodies: &mut RigidBodies) {
        if bodies.has_water() {
            let moves = (!self.is_resting()).then_some(&self.velocities[..]);
            bodies.leave(self.wet.key, self.desc.cells, &self.positions, moves);
        }
    }
}
