use super::muscles::{self, Bone, Muscle};
use super::ragdoll::PARKED;
use super::{Place, SETTLING, SLOW, SLOW_TURN, Shape, pose, vector};
use rapier3d::prelude::{
    ColliderBuilder, ColliderSet, ImpulseJointSet, InteractionGroups, RigidBodyBuilder, RigidBodyHandle,
    RigidBodySet, Vector,
};
use thrust_core::math::{Quat, Vec3};

pub struct Sets<'a> {
    pub bodies: &'a mut RigidBodySet,
    pub colliders: &'a mut ColliderSet,
    pub joints: &'a mut ImpulseJointSet,
}

#[derive(Clone, Debug)]
pub struct Doll {
    handles: Vec<RigidBodyHandle>,
    middles: Vec<Vec3>,
    muscles: Vec<Muscle>,
    awake: bool,
    limp: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoneState {
    pub place: Place,
    pub velocity: Vec3,
    pub spin: Vec3,
}

impl Doll {
    pub fn new(sets: Sets<'_>, bones: &[Bone], groups: InteractionGroups) -> Self {
        let mut handles = Vec::with_capacity(bones.len());
        let mut middles = Vec::with_capacity(bones.len());
        for bone in bones {
            let (turn, start) = bone.place;
            let shape = Shape::capsule(Vec3::ZERO, turn.inverse() * (bone.end - start), bone.radius);
            let body = RigidBodyBuilder::dynamic()
                .pose(pose(turn, start + turn * shape.center))
                .linear_damping(0.4)
                .angular_damping(1.0)
                .ccd_enabled(true)
                .enabled(false);
            let handle = sets.bodies.insert(body);
            let collider = ColliderBuilder::new(shape.shape.clone())
                .mass(bone.mass)
                .friction(0.8)
                .collision_groups(groups);
            sets.colliders.insert_with_parent(collider, handle, sets.bodies);
            handles.push(handle);
            middles.push(shape.center);
        }
        let muscles = muscles::join(sets.joints, bones, &handles);
        let mut doll = Self {
            handles,
            middles,
            muscles,
            awake: false,
            limp: true,
        };
        doll.stow(sets.bodies);
        doll
    }

    pub fn handles(&self) -> &[RigidBodyHandle] {
        &self.handles
    }

    pub fn is_awake(&self) -> bool {
        self.awake
    }

    pub fn fall(&mut self, bodies: &mut RigidBodySet, now: &[Place], before: &[Place], delta: f32) {
        self.awake = true;
        self.limp = true;
        for (index, handle) in self.handles.iter().enumerate() {
            let Some(body) = bodies.get_mut(*handle) else {
                continue;
            };
            let middle = |place: &Place| place.1 + place.0 * self.middles[index];
            let (now, before) = (&now[index], &before[index]);
            body.set_enabled(true);
            body.set_position(pose(now.0, middle(now)), true);
            let rate = delta.max(1e-4);
            body.set_linvel(vector((middle(now) - middle(before)) / rate), true);
            body.set_angvel(vector(muscles::turning(now, before, rate)), true);
        }
    }

    pub fn states(&self, bodies: &RigidBodySet) -> impl Iterator<Item = BoneState> {
        self.handles.iter().filter_map(|handle| {
            let body = bodies.get(*handle)?;
            let now = body.position();
            Some(BoneState {
                place: (
                    Quat::from_array(now.rotation.to_array()),
                    Vec3::from_array(now.translation.to_array()),
                ),
                velocity: Vec3::from_array(body.linvel().to_array()),
                spin: Vec3::from_array(body.angvel().to_array()),
            })
        })
    }

    pub fn is_limp(&self) -> bool {
        self.limp
    }

    pub fn restore(&mut self, bodies: &mut RigidBodySet, states: &[BoneState], limp: bool) {
        self.awake = true;
        self.limp = limp;
        for (handle, state) in self.handles.iter().zip(states) {
            if let Some(body) = bodies.get_mut(*handle) {
                body.set_enabled(true);
                body.set_position(pose(state.place.0, state.place.1), true);
                body.set_linvel(vector(state.velocity), true);
                body.set_angvel(vector(state.spin), true);
            }
        }
    }

    pub fn stow(&mut self, bodies: &mut RigidBodySet) {
        self.awake = false;
        for handle in &self.handles {
            if let Some(body) = bodies.get_mut(*handle) {
                body.set_position(pose(Quat::IDENTITY, Vec3::Y * PARKED), false);
                body.set_linvel(Vector::ZERO, false);
                body.set_angvel(Vector::ZERO, false);
                body.set_enabled(false);
            }
        }
    }

    pub fn flex(&mut self, joints: &mut ImpulseJointSet, turns: &[Quat], strength: f32) {
        self.limp = strength <= 0.0;
        muscles::flex(joints, &self.muscles, turns, strength);
    }

    pub fn brake(&self, bodies: &mut RigidBodySet) {
        for handle in self.handles.iter().filter(|_| self.awake && self.limp) {
            if let Some(body) = bodies.get_mut(*handle)
                && !body.is_sleeping()
                && body.linvel().length() < SLOW
                && body.angvel().length() < SLOW_TURN
            {
                body.set_linvel(body.linvel() * SETTLING, false);
                body.set_angvel(body.angvel() * SETTLING, false);
            }
        }
    }

    pub fn places(&self, bodies: &RigidBodySet, output: &mut [Place]) {
        let bones = self.handles.iter().zip(&self.middles);
        for (place, (handle, middle)) in output.iter_mut().zip(bones) {
            if let Some(body) = bodies.get(*handle) {
                let now = body.position();
                let turn = Quat::from_array(now.rotation.to_array());
                *place = (
                    turn,
                    Vec3::from_array(now.translation.to_array()) - turn * *middle,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rapier3d::prelude::{PhysicsWorld, SharedShape};
    use thrust_core::math::vec3;

    #[test]
    fn a_doll_falls_in_a_world_of_somebody_else() {
        let mut world = PhysicsWorld {
            gravity: vector(vec3(0.0, -9.81, 0.0)),
            ..PhysicsWorld::default()
        };
        world.integration_parameters.dt = 1.0 / 60.0;
        let floor =
            ColliderBuilder::new(SharedShape::cuboid(9.0, 0.5, 9.0)).translation(vector(Vec3::Y * -0.5));
        world.colliders.insert(floor);
        let bone = |parent, low: f32| Bone {
            parent,
            place: (Quat::IDENTITY, vec3(0.0, low, 0.0)),
            end: vec3(0.0, low + 0.3, 0.0),
            radius: 0.06,
            mass: 5.0,
            swing: [[-1.0, 1.0]; 2],
            twist: 0.3,
            friction: 1.5,
        };
        let bones = [bone(None, 1.0), bone(Some(0), 1.4), bone(Some(1), 1.8)];
        let sets = Sets {
            bodies: &mut world.bodies,
            colliders: &mut world.colliders,
            joints: &mut world.impulse_joints,
        };
        let mut doll = Doll::new(sets, &bones, InteractionGroups::default());
        world.step();
        let now = bones.map(|bone| bone.place);
        let before = now.map(|place| (place.0, place.1 - Vec3::X * 0.03));
        doll.fall(&mut world.bodies, &now, &before, 1.0 / 60.0);
        let mut places = now;
        for _ in 0..600 {
            doll.brake(&mut world.bodies);
            world.step();
            doll.places(&world.bodies, &mut places);
            for pair in places.windows(2) {
                let end = pair[0].1 + pair[0].0 * (Vec3::Y * 0.4);
                assert!(end.distance(pair[1].1) < 0.03);
            }
        }
        assert!(places.iter().all(|place| (0.03..0.5).contains(&place.1.y)));
        for handle in doll.handles() {
            assert!(world.bodies[*handle].linvel().length() < 0.02);
        }
        let states: Vec<_> = doll.states(&world.bodies).collect();
        doll.stow(&mut world.bodies);
        world.step();
        assert!(!doll.is_awake());
        doll.restore(&mut world.bodies, &states, true);
        assert!(doll.states(&world.bodies).eq(states.iter().copied()));
        (0..60).for_each(|_| world.step());
        let mut later = places;
        doll.places(&world.bodies, &mut later);
        for (place, later) in places.iter().zip(&later) {
            assert!(place.1.distance(later.1) < 0.01);
        }
    }
}
