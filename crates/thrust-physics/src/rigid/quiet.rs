use super::{RigidBodies, STEP, pose, vector};
use rapier3d::prelude::{RigidBody, RigidBodyActivation};
use thrust_core::math::{Quat, Vec3};

const MARGIN: f32 = 0.05;
const SWAY: f32 = 0.002;
const PATIENCE: f32 = 0.5;
const SLACK: f32 = 0.5;

#[derive(Clone)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub(super) struct Calm {
    anchor: (Quat, Vec3),
    time: f32,
}

pub(super) fn place(state: &RigidBody) -> (Quat, Vec3) {
    let place = state.position();
    let turn = Quat::from_array(place.rotation.to_array());
    (turn, Vec3::from_array(place.translation.to_array()))
}

impl Calm {
    pub fn at(anchor: (Quat, Vec3)) -> Self {
        Self { anchor, time: 0.0 }
    }

    pub fn is_calm(&self) -> bool {
        self.time >= PATIENCE
    }

    pub fn shift(&mut self, way: Vec3) {
        self.anchor.1 -= way;
    }

    pub fn follow(&mut self, now: (Quat, Vec3), reach: f32) -> bool {
        let turn = 2.0
            * (now.0.xyz() * self.anchor.0.w
                - self.anchor.0.xyz() * now.0.w
                - now.0.xyz().cross(self.anchor.0.xyz()))
            .length();
        let was_calm = self.time >= PATIENCE;
        if now.1.distance(self.anchor.1) + turn * reach > SWAY {
            *self = Self::at(now);
        } else {
            self.time += STEP;
        }
        was_calm != (self.time >= PATIENCE)
    }

    pub fn soothe(&self, state: &mut RigidBody) {
        state.activation_mut().normalized_linear_threshold = if self.time >= PATIENCE {
            SLACK
        } else {
            RigidBodyActivation::default_normalized_linear_threshold()
        };
    }
}

fn passes(center: Vec3, reach: f32, from: Vec3, goal: Vec3) -> bool {
    let middle = (from + goal) * 0.5;
    let near = reach + MARGIN + from.distance(goal) * 0.5;
    center.distance_squared(middle) < near * near
}

impl RigidBodies {
    pub(super) fn is_quiet(&self, walker: Vec3) -> bool {
        let (half, radius) = self.walker_size;
        let near = |center: Vec3, reach: f32| {
            let up = Vec3::Y * (center.y - walker.y).clamp(-half, half);
            passes(center, reach + radius, self.walker_from + up, walker + up)
        };
        if self.changed
            || !self.softs_rest(near)
            || !self.ropes_rest(near)
            || !self.waters_rest()
            || !self.swell_rests()
        {
            return false;
        }
        self.bodies.iter().all(|body| {
            let center = body.now.1;
            let up = Vec3::Y * (center.y - walker.y).clamp(-half, half);
            self.world
                .bodies
                .get(body.handle)
                .is_none_or(|state| state.is_sleeping() || state.is_fixed())
                && !passes(center, body.reach + radius, self.walker_from + up, walker + up)
                && !self.pushers.iter().any(|pusher| {
                    pusher.present && passes(center, body.reach + pusher.radius, pusher.from, pusher.goal)
                })
        })
    }

    pub(super) fn skip(&mut self, steps: u32, walker: Vec3) {
        if steps == 0 {
            return;
        }
        self.pending -= steps as f32 * STEP;
        if let Some(swell) = &mut self.swell {
            swell.go(swell.time() + f64::from(STEP) * f64::from(steps));
        }
        self.walker_from = walker;
        self.stale = true;
        for pusher in &mut self.pushers {
            pusher.from = pusher.goal;
        }
        for body in &mut self.bodies {
            body.before = body.now;
        }
    }

    pub(super) fn catch_up(&mut self) {
        self.changed = false;
        if !std::mem::take(&mut self.stale) {
            return;
        }
        if let Some(state) = self.world.bodies.get_mut(self.walker) {
            state.set_position(pose(Quat::IDENTITY, self.walker_from), false);
        }
        for pusher in self.pushers.iter().filter(|pusher| pusher.present) {
            if let Some(state) = self.world.bodies.get_mut(pusher.handle) {
                state.set_translation(vector(pusher.from), false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{BodyDesc, RigidBodies, Shape, Surroundings};
    use thrust_core::math::{Quat, Vec3, vec3};

    fn table() -> RigidBodies {
        let mut bodies = RigidBodies::new(0.2, 1.7);
        bodies.surround(Surroundings {
            water: None,
            fastest: 15.0,
        });
        bodies.add_wall(vec3(0.0, -0.5, 0.0), vec3(5.0, 0.5, 5.0), 0.0);
        bodies
    }

    fn desc(rotation: Quat, position: Vec3) -> BodyDesc {
        BodyDesc {
            rotation,
            position,
            mass: 0.4,
            friction: 0.7,
            bounce: 0.2,
            drag: 0.25,
            buoyancy: 0.0,
        }
    }

    fn cylinder(radius: f32, height: f32) -> Vec<Vec3> {
        let edge = (radius.min(height) * 0.12).min(0.01);
        let half = height * 0.5;
        let rings = [
            (radius - edge, -half),
            (radius, edge - half),
            (radius, half - edge),
            (radius - edge, half),
        ];
        let around = |(wide, y): (f32, f32)| {
            (0..24).map(move |side| {
                let (sin, cos) = (side as f32 / 24.0 * std::f32::consts::TAU).sin_cos();
                vec3(wide * cos, y, wide * sin)
            })
        };
        rings.into_iter().flat_map(around).collect()
    }

    fn cube(side: f32) -> Shape {
        let corner = |index: usize| Vec3::from_array([0, 1, 2].map(|bit| (index >> bit & 1) as f32 - 0.5));
        Shape::hull((0..8).map(|index| corner(index) * side)).unwrap()
    }

    fn moved_after(bodies: &mut RigidBodies, wait: usize) -> usize {
        let mut moved = 0;
        for frame in 0..wait + 90 {
            bodies.advance(1.0 / 90.0, None, |_, _| moved += usize::from(frame >= wait));
        }
        moved
    }

    #[test]
    fn a_standing_cylinder_comes_to_rest() {
        for step in 0..24 {
            let lean = [0.0, 0.12, 3.1][step % 3];
            let turn = Quat::from_rotation_x(lean) * Quat::from_rotation_y(step as f32 * 0.37);
            for (radius, height) in [(0.04, 0.12), (0.03, 0.1), (0.1, 0.05)] {
                let points = cylinder(radius, height);
                let low = points
                    .iter()
                    .map(|point| (turn * *point).y)
                    .fold(f32::MAX, f32::min);
                let mut bodies = table();
                let shape = Shape::hull(points.iter().copied()).unwrap();
                let place = vec3(0.1, 0.005 + step as f32 * 0.001 - low, 0.0);
                bodies.add(&shape, desc(turn, place));
                bodies.release(0, Vec3::ZERO, Vec3::ZERO);
                assert_eq!(moved_after(&mut bodies, 270), 0, "{step} {radius} {height}");
            }
        }
    }

    #[test]
    fn a_stack_of_boxes_stands_and_rests() {
        for side in [0.06, 0.3, 1.0] {
            let mut bodies = table();
            for level in 0..5 {
                let place = vec3(0.0, side * 0.5 + level as f32 * (side + 0.002), 0.0);
                let turn = Quat::from_rotation_y(level as f32 * 0.1);
                let body = bodies.add(&cube(side), desc(turn, place));
                bodies.release(body, Vec3::ZERO, Vec3::ZERO);
            }
            assert_eq!(moved_after(&mut bodies, 450), 0, "{side}");
            let top = bodies.place(4).translation.y;
            assert!((top - side * 4.5).abs() < 0.012, "{side}: {top}");
        }
    }

    #[test]
    fn a_hand_after_a_long_quiet_pushes_without_a_blow() {
        let mut bodies = table();
        bodies.add(&cube(0.1), desc(Quat::IDENTITY, vec3(0.0, 0.05, 0.0)));
        let finger = bodies.add_pusher(0.02);
        bodies.rest();
        let (mut fastest, mut frames) = (0.0f32, 0);
        for frame in 0..290 {
            let x = -2.0 + frame as f32 * 0.0065;
            bodies.push(finger, Some(vec3(x, 0.05, 0.0)));
            bodies.advance(1.0 / 90.0, None, |_, _| frames += 1);
            fastest = fastest.max(bodies.velocity(0).length());
        }
        assert_eq!(frames, 0);
        for frame in 290..320 {
            let x = -2.0 + frame as f32 * 0.0065;
            bodies.push(finger, Some(vec3(x, 0.05, 0.0)));
            bodies.advance(1.0 / 90.0, None, |_, _| frames += 1);
            fastest = fastest.max(bodies.velocity(0).length());
        }
        assert!(frames > 5 && bodies.place(0).translation.x > 0.05);
        assert!(fastest < 1.2, "{fastest}");
    }

    #[test]
    fn a_body_falls_when_the_hand_under_it_goes_away() {
        let mut bodies = table();
        bodies.add(&cube(0.1), desc(Quat::IDENTITY, vec3(0.0, 1.0, 0.0)));
        let spots = [-0.03, 0.03].map(|x| [-0.03, 0.03].map(|z| vec3(x, 0.93, z)));
        let fingers = spots.map(|row| row.map(|_| bodies.add_pusher(0.02)));
        for (finger, spot) in fingers.as_flattened().iter().zip(spots.as_flattened()) {
            bodies.push(*finger, Some(*spot));
        }
        bodies.release(0, Vec3::ZERO, Vec3::ZERO);
        moved_after(&mut bodies, 90);
        assert!((bodies.place(0).translation.y - 1.0).abs() < 0.02);
        for finger in fingers.as_flattened() {
            bodies.push(*finger, None);
        }
        moved_after(&mut bodies, 90);
        assert!(bodies.place(0).translation.y < 0.06);
    }
}
