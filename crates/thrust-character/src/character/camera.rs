use super::{Around, Character, Input, Outcome, eased, nearer};
use thrust_core::math::{Quat, Vec3, vec3};

const STEEPEST: [f32; 2] = [-1.2, 1.3];

pub(super) fn ahead(yaw: f32, pitch: f32) -> Vec3 {
    Quat::from_rotation_y(yaw) * Quat::from_rotation_x(-pitch) * Vec3::Z
}

fn roll(forward: Vec3, lean: Quat) -> f32 {
    if lean == Quat::IDENTITY {
        return 0.0;
    }
    let level = forward.cross(Vec3::Y).normalize_or(Vec3::X);
    let right = forward.cross(lean * Vec3::Y);
    right.dot(level.cross(forward)).atan2(right.dot(level))
}

impl Character {
    pub(super) fn turn_view(&mut self, input: &Input) {
        let look = &mut self.memory.look;
        look.x = nearer(0.0, look.x + input.look.x);
        look.y = (look.y + input.look.y).clamp(STEEPEST[0], STEEPEST[1]);
    }

    pub(super) fn film(&mut self, delta: f32, around: &mut Around<'_>, outcome: &mut Outcome) {
        let (settings, memory) = (&self.settings, &mut self.memory);
        let down = memory.down;
        let lean = memory.lean;
        let mut free_way = |from: Vec3, to: Vec3| (around.free_way)(lean * from, lean * to);
        let base = if down {
            lean.inverse() * self.places[0][self.body.hips].1 - Vec3::Y * 0.7
        } else {
            self.feet
        };
        if memory.pivot.distance_squared(base) > 9.0 {
            memory.pivot = base;
        }
        let share = vec3(eased(24.0, delta), eased(9.0, delta), eased(24.0, delta));
        memory.pivot += (base - memory.pivot) * share;
        let forward = ahead(memory.look.x, memory.look.y);
        let side = Quat::from_rotation_y(memory.look.x);
        let center = memory.pivot + Vec3::Y * settings.pivot.y;
        let aside = side * vec3(settings.pivot.x, 0.0, settings.pivot.z);
        let shoulder = center + aside * free_way(center, center + aside);
        let back = shoulder - forward * settings.distance;
        let free = free_way(shoulder, back) * settings.distance;
        memory.distance = if free < memory.distance {
            free
        } else {
            memory.distance + (free - memory.distance) * eased(4.0, delta)
        };
        outcome.eye = lean * (shoulder - forward * memory.distance);
        outcome.forward = lean * forward;
        outcome.roll = roll(outcome.forward, lean);
    }
}
