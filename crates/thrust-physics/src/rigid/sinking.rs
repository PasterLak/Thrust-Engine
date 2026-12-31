use super::RigidBodies;
use rapier3d::prelude::{RigidBody, Vector};

impl RigidBodies {
    pub fn set_floor(&mut self, height: Option<f32>) {
        self.floor = height;
        self.changed = true;
    }

    pub fn is_lost(&self, body: usize) -> bool {
        self.floor.is_some_and(|floor| self.bodies[body].now.1.y < floor)
    }

    pub(super) fn stop_lost(&mut self) {
        let Some(floor) = self.floor else {
            return;
        };
        for body in &self.bodies {
            let falls = |state: &RigidBody| {
                let moves = state.is_dynamic() && state.is_enabled() && !state.is_sleeping();
                moves && state.translation().y < floor
            };
            if body.held.is_none()
                && self.world.bodies.get(body.handle).is_some_and(falls)
                && let Some(state) = self.world.bodies.get_mut(body.handle)
            {
                state.set_linvel(Vector::ZERO, false);
                state.set_angvel(Vector::ZERO, false);
                state.sleep();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{BodyDesc, RigidBodies, Shape};
    use thrust_core::math::{I64Vec3, Quat, Vec3};
    use thrust_core::world::Shift;

    fn falling(count: usize, floor: Option<f32>) -> RigidBodies {
        let mut bodies = RigidBodies::new(0.3, 1.7);
        bodies.surround(crate::Surroundings {
            water: None,
            fastest: 30.0,
        });
        bodies.set_floor(floor);
        for index in 0..count {
            let desc = BodyDesc {
                rotation: Quat::IDENTITY,
                position: Vec3::Y * index as f32,
                mass: 1.0,
                friction: 0.5,
                bounce: 0.2,
                drag: 0.1,
                buoyancy: 0.0,
            };
            let body = bodies.add(&Shape::ball(Vec3::ZERO, 0.2), desc);
            bodies.release(body, Vec3::ZERO, Vec3::X);
        }
        bodies
    }

    fn moves(bodies: &mut RigidBodies, seconds: usize) -> usize {
        let mut moved = 0;
        for frame in 0..seconds * 60 {
            let last = frame >= (seconds - 1) * 60;
            bodies.advance(1.0 / 60.0, None, |_, _| moved += usize::from(last));
        }
        moved
    }

    #[test]
    fn a_body_below_the_floor_of_the_world_sleeps() {
        assert_eq!(moves(&mut falling(1, None), 12), 60);
        let mut bodies = falling(3, Some(-40.0));
        assert_eq!(moves(&mut bodies, 12), 0);
        assert!(bodies.is_quiet(Vec3::Y * -500.0));
        assert!((0..3).all(|body| bodies.is_lost(body)));
        assert!(bodies.place(0).translation.y > -42.0);
        bodies.put(0, Quat::IDENTITY, Vec3::ZERO);
        assert!(!bodies.is_lost(0) && moves(&mut bodies, 1) > 0);
    }

    #[test]
    fn the_floor_follows_the_origin() {
        let mut bodies = falling(1, Some(-40.0));
        let shift = Shift(I64Vec3::Y);
        let way = shift.meters().y;
        bodies.shift(shift);
        assert_eq!(moves(&mut bodies, 12), 0);
        assert!((bodies.place(0).translation.y + 40.0 + way).abs() < 2.0);
    }
}
