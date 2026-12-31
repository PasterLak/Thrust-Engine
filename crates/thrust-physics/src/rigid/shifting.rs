use super::{RigidBodies, vector};
use rapier3d::prelude::Vector;
use thrust_core::math::vec2;
use thrust_core::world::Shift;

impl RigidBodies {
    pub fn shift(&mut self, shift: Shift) {
        let way = shift.meters();
        let back = vector(way);
        let world = &mut self.world;
        for body in &mut self.bodies {
            body.asleep |= world
                .bodies
                .get(body.handle)
                .is_some_and(|state| state.is_sleeping());
        }
        for (_, body) in world.bodies.iter_mut() {
            let place = body.translation() - back;
            body.set_translation(place, false);
        }
        for (_, collider) in world.colliders.iter_mut() {
            if collider.parent().is_none() {
                collider.set_translation(collider.translation() - back);
            }
        }
        for body in &mut self.bodies {
            body.before.1 -= way;
            body.now.1 -= way;
            body.calm.shift(way);
            if let Some(held) = &mut body.held {
                held.shift(way);
            }
        }
        for pusher in &mut self.pushers {
            pusher.from -= way;
            pusher.goal -= way;
        }
        self.shift_softs(way);
        self.shift_ropes(way);
        self.shift_waters(way);
        if let Some(swell) = &mut self.swell {
            swell.shift(vec2(way.x, way.z));
        }
        self.zones.shift(way);
        self.walker_from -= way;
        if let Some(water) = &mut self.surroundings.water {
            *water -= way.y;
        }
        if let Some(floor) = &mut self.floor {
            *floor -= way.y;
        }
        self.changed = true;
        self.shifted = true;
    }

    pub(super) fn sleep_on(&mut self) {
        if !std::mem::take(&mut self.shifted) {
            return;
        }
        for body in &mut self.bodies {
            if std::mem::take(&mut body.asleep)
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
    use super::*;
    use crate::rigid::{BodyDesc, Shape};
    use thrust_core::math::{I64Vec3, Quat, Vec3, vec3};

    fn pile() -> RigidBodies {
        let mut bodies = RigidBodies::new(0.3, 1.7);
        bodies.add_wall(vec3(0.0, -0.5, 0.0), vec3(20.0, 0.5, 20.0), 0.0);
        let corners = (0..8).map(|corner: u32| {
            let side = |bit: u32| if corner >> bit & 1 == 0 { -0.25 } else { 0.25 };
            vec3(side(0), side(1), side(2))
        });
        let shape = Shape::hull(corners).unwrap();
        for level in 0..5 {
            bodies.add(
                &shape,
                BodyDesc {
                    rotation: Quat::IDENTITY,
                    position: vec3(0.0, 0.25 + level as f32 * 0.5, 0.0),
                    mass: 5.0,
                    friction: 0.8,
                    bounce: 0.0,
                    drag: 0.1,
                    buoyancy: 1.0,
                },
            );
        }
        bodies
    }

    #[test]
    fn a_pile_sleeps_through_shifts() {
        let mut bodies = pile();
        bodies.rest();
        (0..60).for_each(|_| bodies.advance(1.0 / 60.0, None, |_, _| {}));
        let before: Vec<_> = (0..5).map(|body| bodies.place(body).translation).collect();
        let shifts = [
            I64Vec3::new(4, 0, -5),
            I64Vec3::new(-8, 1, 3),
            I64Vec3::new(4, -1, 2),
        ];
        for shift in shifts {
            bodies.shift(Shift(shift));
            for _ in 0..60 {
                bodies.advance(1.0 / 60.0, None, |body, _| panic!("{body} moved"));
            }
        }
        for (body, before) in before.into_iter().enumerate() {
            assert!(bodies.place(body).translation.distance(before) < 1e-3);
        }
    }

    #[test]
    fn a_fall_goes_on_through_a_shift() {
        let run = |shifts: bool| {
            let mut bodies = pile();
            bodies.put(4, Quat::from_rotation_z(0.4), vec3(0.1, 4.0, 0.0));
            let shift = Shift(I64Vec3::new(2, 0, 1));
            let mut way = Vec3::ZERO;
            for frame in 0..240 {
                if shifts && frame % 40 == 20 {
                    bodies.shift(shift);
                    way += shift.meters();
                }
                bodies.advance(1.0 / 60.0, None, |_, _| {});
            }
            Vec3::from(bodies.place(4).translation) + way
        };
        let (still, moved) = (run(false), run(true));
        assert!((still.y - moved.y).abs() < 0.05, "{still} {moved}");
        assert!(still.distance(moved) < 0.6, "{still} {moved}");
    }
}
