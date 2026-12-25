use super::{GRAVITY, Place, RigidBodies, STEP, groups, pose, vector};
use rapier3d::prelude::{
    ColliderBuilder, Group, QueryFilter, Ray, RigidBodyBuilder, RigidBodyHandle, SharedShape, Vector,
};
use thrust_core::math::{Affine3A, Quat, Vec3};

const PULL: f32 = 0.35;
const FASTEST_HOLD: f32 = 25.0;
const FASTEST_TURN: f32 = 40.0;
const JUMP: f32 = 1.0;
const AWAY: Vec3 = Vec3::new(0.0, -400.0, 0.0);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surroundings {
    pub water: Option<f32>,
    pub fastest: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contact {
    pub body: Option<usize>,
    pub distance: f32,
    pub normal: Vec3,
}

pub(super) struct Pusher {
    pub handle: RigidBodyHandle,
    pub from: Vec3,
    pub goal: Vec3,
    pub step: Vec3,
    pub radius: f32,
    pub present: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Held {
    from: Place,
    goal: Place,
}

impl Held {
    fn at(&self, share: f32) -> Place {
        (
            self.from.0.slerp(self.goal.0, share),
            self.from.1.lerp(self.goal.1, share),
        )
    }

    pub fn shift(&mut self, way: Vec3) {
        self.from.1 -= way;
        self.goal.1 -= way;
    }

    pub fn start(&self) -> Vec3 {
        self.from.1
    }

    pub fn shown(&self, now: Place) -> Place {
        let turn = (self.goal.0 * self.from.0.inverse()).normalize();
        ((turn * now.0).normalize(), now.1 + self.goal.1 - self.from.1)
    }
}

fn turn_between(from: Quat, to: Quat) -> Vec3 {
    let turn = to * from.inverse();
    let near = if turn.w < 0.0 { -turn } else { turn };
    near.normalize().to_scaled_axis()
}

impl Default for Surroundings {
    fn default() -> Self {
        Self {
            water: Some(0.0),
            fastest: super::FASTEST,
        }
    }
}

impl RigidBodies {
    pub fn surround(&mut self, surroundings: Surroundings) {
        self.surroundings = surroundings;
    }

    pub fn place(&self, body: usize) -> Affine3A {
        let body = &self.bodies[body];
        Affine3A::from_rotation_translation(body.now.0, body.now.1 - body.now.0 * body.center)
    }

    pub fn put(&mut self, body: usize, rotation: Quat, position: Vec3) {
        let body = &mut self.bodies[body];
        let place = (rotation, position + rotation * body.center);
        body.before = place;
        body.now = place;
        body.moving = true;
        if let Some(state) = self.world.bodies.get_mut(body.handle) {
            state.set_position(pose(place.0, place.1), true);
            state.set_linvel(Vector::ZERO, true);
            state.set_angvel(Vector::ZERO, true);
        }
    }

    pub fn hold(&mut self, body: usize, rotation: Quat, position: Vec3) {
        let body = &mut self.bodies[body];
        let goal = (rotation, position + rotation * body.center);
        let from = match &body.held {
            Some(held) if held.goal.1.distance(goal.1) < JUMP => held.from,
            _ => goal,
        };
        body.held = Some(Held { from, goal });
        body.moving = true;
        if let Some(state) = self.world.bodies.get_mut(body.handle) {
            state.wake_up(true);
        }
    }

    pub fn is_held(&self, body: usize) -> bool {
        self.bodies[body].held.is_some()
    }

    pub fn release(&mut self, body: usize, velocity: Vec3, spin: Vec3) {
        let body = &mut self.bodies[body];
        body.held = None;
        if let Some(state) = self.world.bodies.get_mut(body.handle) {
            state.wake_up(true);
            state.wake_up(true);
            state.set_linvel(vector(velocity), true);
            state.set_angvel(vector(spin), true);
        }
    }

    pub fn velocity(&self, body: usize) -> Vec3 {
        let state = self.world.bodies.get(self.bodies[body].handle);
        state.map_or(Vec3::ZERO, |state| Vec3::from_array(state.linvel().to_array()))
    }

    pub fn push_away(&mut self, center: Vec3, reach: f32, speed: f32) {
        for body in &self.bodies {
            let away = body.now.1 - center;
            let distance = away.length();
            if distance < reach
                && let Some(state) = self.world.bodies.get_mut(body.handle)
            {
                let direction = (away / distance.max(1e-3) + Vec3::Y * 0.5).normalize();
                let added = direction * speed * (1.0 - distance / reach);
                state.set_linvel(state.linvel() + vector(added), true);
            }
        }
    }

    pub fn nearest(&self, point: Vec3, reach: f32) -> Option<(usize, f32)> {
        let mut found: Option<(usize, f32)> = None;
        for (index, body) in self.bodies.iter().enumerate() {
            let limit = found.map_or(reach, |(_, distance)| distance);
            if body.now.1.distance(point) - body.reach > limit {
                continue;
            }
            let local = body.now.0.inverse() * (point - body.now.1);
            let distance = body.shape.distance_to_local_point(vector(local), true);
            if distance <= limit {
                found = Some((index, distance));
            }
        }
        found
    }

    pub fn aim(&self, origin: Vec3, direction: Vec3, reach: f32) -> Option<Contact> {
        let filter = QueryFilter::default().groups(groups(Group::ALL, super::REST));
        let ray = Ray::new(vector(origin), vector(direction));
        let (collider, hit) = self
            .world
            .query_pipeline_with_filter(filter)
            .cast_ray_and_get_normal(&ray, reach, true)?;
        let parent = self
            .world
            .colliders
            .get(collider)
            .and_then(|found| found.parent());
        Some(Contact {
            body: parent.and_then(|handle| self.bodies.iter().position(|body| body.handle == handle)),
            distance: hit.time_of_impact,
            normal: Vec3::from_array(hit.normal.to_array()),
        })
    }

    pub fn add_pusher(&mut self, radius: f32) -> usize {
        let body = RigidBodyBuilder::kinematic_position_based()
            .translation(vector(AWAY))
            .enabled(false);
        let handle = self.world.bodies.insert(body);
        let ball = ColliderBuilder::new(SharedShape::ball(radius))
            .friction(0.6)
            .collision_groups(groups(super::WALKER, super::REST));
        self.world
            .colliders
            .insert_with_parent(ball, handle, &mut self.world.bodies);
        self.pushers.push(Pusher {
            handle,
            from: AWAY,
            goal: AWAY,
            step: Vec3::ZERO,
            radius,
            present: false,
        });
        self.pushers.len() - 1
    }

    pub fn push(&mut self, pusher: usize, place: Option<Vec3>) {
        let pusher = &mut self.pushers[pusher];
        let present = place.is_some();
        let goal = place.unwrap_or(AWAY);
        let step = goal - pusher.goal;
        pusher.step = if present && step.length() < JUMP {
            step
        } else {
            Vec3::ZERO
        };
        pusher.goal = goal;
        if present == pusher.present && pusher.goal.distance(pusher.from) < JUMP {
            return;
        }
        pusher.from = pusher.goal;
        self.changed |= present || pusher.present;
        if let Some(state) = self.world.bodies.get_mut(pusher.handle) {
            state.set_enabled(present);
            state.set_position(pose(Quat::IDENTITY, pusher.goal), false);
        }
        pusher.present = present;
    }

    pub(super) fn move_pushers(&mut self, share: f32) {
        for pusher in self.pushers.iter_mut().filter(|pusher| pusher.present) {
            let next = pusher.from.lerp(pusher.goal, share);
            if share >= 1.0 {
                pusher.from = pusher.goal;
            }
            if let Some(state) = self.world.bodies.get_mut(pusher.handle) {
                state.set_next_kinematic_translation(vector(next));
            }
        }
    }

    pub(super) fn pull(&mut self, step: u32, steps: u32) {
        for body in &mut self.bodies {
            let (Some(held), Some(state)) = (&mut body.held, self.world.bodies.get_mut(body.handle)) else {
                continue;
            };
            let place = state.position();
            let at = Vec3::from_array(place.translation.to_array());
            let turned = Quat::from_array(place.rotation.to_array());
            let last = held.at((step - 1) as f32 / steps as f32);
            let next = held.at(step as f32 / steps as f32);
            let way = (last.1 - at) * PULL + next.1 - last.1;
            let turn = turn_between(turned, last.0) * PULL + turn_between(last.0, next.0);
            let speed = (way / STEP).clamp_length_max(FASTEST_HOLD) + Vec3::Y * GRAVITY * STEP;
            let spin = (turn / STEP).clamp_length_max(FASTEST_TURN);
            state.set_linvel(vector(speed), true);
            state.set_angvel(vector(spin), true);
            if step == steps {
                held.from = held.goal;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BodyDesc, Shape};
    use thrust_core::math::vec3;

    fn world() -> RigidBodies {
        let mut bodies = RigidBodies::new(0.3, 1.7);
        bodies.surround(Surroundings {
            water: None,
            fastest: 20.0,
        });
        bodies.add_wall(vec3(0.0, -0.5, 0.0), vec3(20.0, 0.5, 20.0), 0.0);
        bodies.add(
            &Shape::ball(Vec3::ZERO, 0.1),
            BodyDesc {
                rotation: Quat::IDENTITY,
                position: vec3(0.0, 0.1, 0.0),
                mass: 0.5,
                friction: 0.7,
                bounce: 0.3,
                drag: 0.1,
                buoyancy: 0.0,
            },
        );
        bodies
    }

    fn run(bodies: &mut RigidBodies, seconds: f32) -> Vec3 {
        for _ in 0..(seconds * 90.0) as usize {
            bodies.advance(1.0 / 90.0, None, |_, _| {});
        }
        bodies.place(0).translation.into()
    }

    #[test]
    fn a_held_body_follows_the_hand_and_flies_when_released() {
        let mut bodies = world();
        let turn = Quat::from_rotation_y(1.0);
        bodies.hold(0, turn, vec3(0.5, 1.2, 0.0));
        let place = run(&mut bodies, 0.5);
        assert!(place.distance(vec3(0.5, 1.2, 0.0)) < 0.01, "{place}");
        assert!(bodies.is_held(0));
        bodies.release(0, vec3(4.0, 2.0, 0.0), Vec3::ZERO);
        let place = run(&mut bodies, 0.4);
        assert!(place.x > 1.9 && place.y > 1.0, "{place}");
    }

    #[test]
    fn a_held_body_keeps_up_with_a_moving_hand() {
        let mut bodies = world();
        for frame in 0..180 {
            let hand = vec3(frame as f32 / 90.0 * 1.5 - 1.5, 1.0, 0.0);
            bodies.hold(0, Quat::from_rotation_y(frame as f32 * 0.05), hand);
            let mut shown = Vec3::ZERO;
            bodies.advance(1.0 / 90.0, None, |_, place| shown = place.translation.into());
            assert!(
                frame < 20 || shown.distance(hand) < 0.002,
                "{frame}: {shown} {hand}"
            );
        }
    }

    #[test]
    fn a_held_body_stops_at_a_wall() {
        let mut bodies = world();
        bodies.add_wall(vec3(1.0, 1.0, 0.0), vec3(0.1, 1.0, 1.0), 0.0);
        bodies.hold(0, Quat::IDENTITY, vec3(0.0, 1.0, 0.0));
        run(&mut bodies, 0.5);
        bodies.hold(0, Quat::IDENTITY, vec3(2.0, 1.0, 0.0));
        let place = run(&mut bodies, 0.5);
        assert!(place.x < 0.9, "{place}");
    }

    #[test]
    fn the_nearest_body_and_the_aimed_one_are_found() {
        let bodies = {
            let mut bodies = world();
            run(&mut bodies, 0.1);
            bodies
        };
        let (body, distance) = bodies.nearest(vec3(0.15, 0.1, 0.0), 0.2).unwrap();
        assert_eq!(body, 0);
        assert!((distance - 0.05).abs() < 0.01, "{distance}");
        assert!(bodies.nearest(vec3(1.0, 1.0, 0.0), 0.2).is_none());
        let hit = bodies.aim(vec3(0.0, 0.1, 3.0), Vec3::NEG_Z, 10.0).unwrap();
        assert_eq!(hit.body, Some(0));
        assert!((hit.distance - 2.9).abs() < 0.02);
        let floor = bodies.aim(vec3(2.0, 1.0, 0.0), Vec3::NEG_Y, 10.0).unwrap();
        assert_eq!(floor.body, None);
        assert!(floor.normal.y > 0.99);
    }

    #[test]
    fn a_pusher_moves_a_resting_body() {
        let mut bodies = world();
        let finger = bodies.add_pusher(0.03);
        for step in 0..60 {
            bodies.push(finger, Some(vec3(-0.4 + step as f32 * 0.01, 0.1, 0.0)));
            bodies.advance(1.0 / 90.0, None, |_, _| {});
        }
        let place = run(&mut bodies, 0.1);
        assert!(place.x > 0.2, "{place}");
    }
}
