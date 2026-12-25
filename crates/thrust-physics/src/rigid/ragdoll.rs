use super::{BodyDesc, Place, RigidBodies, STEP, Shape, pose, vector};
use rapier3d::prelude::{
    GenericJointBuilder, ImpulseJointHandle, JointAxesMask, JointAxis, SharedShape, SphericalJointBuilder,
};
use thrust_core::math::{Affine3A, Quat, Vec3};

const PARKED: f32 = -500.0;
const NEAR: f32 = 1.15;
const DAMPING: f32 = 1.4;
const BENDS: [JointAxis; 3] = [JointAxis::AngX, JointAxis::AngY, JointAxis::AngZ];

#[derive(Clone, Copy, Debug)]
pub struct Bone {
    pub parent: Option<usize>,
    pub place: Place,
    pub end: Vec3,
    pub radius: f32,
    pub mass: f32,
    pub swing: [[f32; 2]; 2],
    pub twist: f32,
    pub friction: f32,
}

#[derive(Clone, Copy, Debug)]
struct Muscle {
    handle: ImpulseJointHandle,
    bones: [usize; 2],
    frames: [Quat; 2],
    friction: f32,
}

#[derive(Clone, Debug)]
pub struct Ragdoll {
    bodies: Vec<usize>,
    muscles: Vec<Muscle>,
    awake: bool,
}

impl Shape {
    pub fn capsule(from: Vec3, to: Vec3, radius: f32) -> Self {
        let center = (from + to) * 0.5;
        Self {
            shape: SharedShape::capsule(vector(from - center), vector(to - center), radius),
            center,
            reach: from.distance(to) * 0.5 + radius,
        }
    }
}

impl Bone {
    fn middle(&self) -> Vec3 {
        (self.place.1 + self.end) * 0.5
    }

    fn meets(&self, other: &Self) -> bool {
        const PARTS: usize = 8;
        let along = |bone: &Self, part: usize| bone.place.1.lerp(bone.end, part as f32 / PARTS as f32);
        let reach = (self.radius + other.radius) * NEAR;
        (0..=PARTS).any(|own| {
            (0..=PARTS).any(|part| along(self, own).distance_squared(along(other, part)) < reach * reach)
        })
    }
}

impl Ragdoll {
    pub fn bodies(&self) -> &[usize] {
        &self.bodies
    }

    pub fn is_awake(&self) -> bool {
        self.awake
    }
}

impl RigidBodies {
    pub fn add_ragdoll(&mut self, bones: &[Bone]) -> Ragdoll {
        let bodies: Vec<_> = bones
            .iter()
            .map(|bone| {
                let (turn, start) = bone.place;
                let shape = Shape::capsule(Vec3::ZERO, turn.inverse() * (bone.end - start), bone.radius);
                let desc = BodyDesc {
                    rotation: turn,
                    position: start,
                    mass: bone.mass,
                    friction: 0.8,
                    bounce: 0.0,
                    drag: 1.0,
                    buoyancy: 1.0,
                };
                self.add(&shape, desc)
            })
            .collect();
        let mut muscles = Vec::with_capacity(bones.len());
        for (index, bone) in bones.iter().enumerate() {
            let child = self.bodies[bodies[index]].handle;
            for (other, before) in bones[..index].iter().enumerate() {
                if bone.parent != Some(other) && bone.meets(before) {
                    let pass = GenericJointBuilder::new(JointAxesMask::empty()).contacts_enabled(false);
                    let before = self.bodies[bodies[other]].handle;
                    self.world
                        .impulse_joints
                        .insert(before, child, pass.build(), false);
                }
            }
            let Some(parent) = bone.parent else { continue };
            let along = (bone.end - bone.place.1).normalize_or(Vec3::Y);
            let frame = Quat::from_rotation_arc(Vec3::X, bone.place.0.inverse() * along);
            let (world, start) = (bone.place.0 * frame, bone.place.1);
            let anchor = |bone: &Bone| {
                let back = bone.place.0.inverse();
                pose(back * world, back * (start - bone.middle()))
            };
            let [bend, lean] = bone.swing;
            let mut joint = SphericalJointBuilder::new()
                .contacts_enabled(false)
                .local_frame1(anchor(&bones[parent]))
                .local_frame2(anchor(bone))
                .limits(JointAxis::AngX, [-bone.twist, bone.twist])
                .limits(JointAxis::AngY, bend)
                .limits(JointAxis::AngZ, lean);
            for axis in BENDS {
                joint = joint.motor_velocity(axis, 0.0, bone.friction);
            }
            let above = self.bodies[bodies[parent]].handle;
            let joints = &mut self.world.impulse_joints;
            muscles.push(Muscle {
                handle: joints.insert(above, child, joint.build(), false),
                bones: [parent, index],
                frames: [parent, index].map(|bone| bones[bone].place.0.inverse() * world),
                friction: bone.friction,
            });
        }
        let mut ragdoll = Ragdoll {
            bodies,
            muscles,
            awake: true,
        };
        self.stow(&mut ragdoll);
        ragdoll
    }

    pub fn fall(&mut self, ragdoll: &mut Ragdoll, now: &[Place], before: &[Place], delta: f32) {
        ragdoll.awake = true;
        self.changed = true;
        for (index, body) in ragdoll.bodies.iter().enumerate() {
            let handle = self.bodies[*body].handle;
            if let Some(state) = self.world.bodies.get_mut(handle) {
                state.set_enabled(true);
            }
            self.bodies[*body].limp = true;
            self.put(*body, now[index].0, now[index].1);
            if delta > 0.0 {
                let turned = now[index].0 * before[index].0.inverse();
                let turned = if turned.w < 0.0 { -turned } else { turned };
                let center = self.bodies[*body].center;
                let middle = |place: &Place| place.1 + place.0 * center;
                let speed = (middle(&now[index]) - middle(&before[index])) / delta;
                self.release(*body, speed, turned.normalize().to_scaled_axis() / delta);
            }
        }
    }

    pub fn flex(&mut self, ragdoll: &Ragdoll, turns: &[Quat], strength: f32) {
        let damping = DAMPING * strength.sqrt();
        for body in &ragdoll.bodies {
            self.bodies[*body].limp = strength <= 0.0;
        }
        for muscle in &ragdoll.muscles {
            let Some(joint) = self.world.impulse_joints.get_mut(muscle.handle, strength > 0.0) else {
                continue;
            };
            let [parent, child] = [0, 1].map(|end| turns[muscle.bones[end]] * muscle.frames[end]);
            let bend = parent.inverse() * child;
            let bend = if bend.w < 0.0 { -bend } else { bend };
            for (axis, part) in BENDS.into_iter().zip(bend.xyz().to_array()) {
                if strength > 0.0 {
                    let goal = 2.0 * part.clamp(-1.0, 1.0).asin();
                    joint.data.set_motor_position(axis, goal, strength, damping);
                } else {
                    joint.data.set_motor(axis, 0.0, 0.0, 0.0, muscle.friction);
                }
            }
        }
    }

    pub fn stow(&mut self, ragdoll: &mut Ragdoll) {
        ragdoll.awake = false;
        for body in &ragdoll.bodies {
            self.put(*body, Quat::IDENTITY, Vec3::Y * PARKED);
            let body = &mut self.bodies[*body];
            body.moving = false;
            body.held = None;
            if let Some(state) = self.world.bodies.get_mut(body.handle) {
                state.sleep();
                state.set_enabled(false);
            }
        }
        self.changed = true;
    }

    pub fn kick(&mut self, body: usize, point: Vec3, impulse: Vec3) {
        let handle = self.bodies[body].handle;
        if let Some(state) = self.world.bodies.get_mut(handle) {
            state.apply_impulse_at_point(vector(impulse), vector(point), true);
        }
    }

    pub fn shown(&self, body: usize) -> Affine3A {
        let blend = (self.pending / STEP).clamp(0.0, 1.0);
        let body = &self.bodies[body];
        let turn = body.before.0.slerp(body.now.0, blend).normalize();
        let middle = body.before.1.lerp(body.now.1, blend);
        Affine3A::from_rotation_translation(turn, middle - turn * body.center)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_core::math::vec3;

    fn body() -> Vec<Bone> {
        let bone = |parent, start: Vec3, end: Vec3, radius, mass, bend: f32| Bone {
            parent,
            place: (Quat::from_rotation_y(0.4), start),
            end,
            radius,
            mass,
            swing: [[-bend, bend]; 2],
            twist: 0.5,
            friction: 1.5,
        };
        let mut bones = vec![
            bone(None, vec3(0.0, 1.0, 0.0), vec3(0.0, 1.45, 0.0), 0.12, 30.0, 0.5),
            bone(Some(0), vec3(0.0, 1.55, 0.0), vec3(0.0, 1.7, 0.0), 0.09, 5.0, 0.6),
        ];
        for side in [-1.0, 1.0] {
            let x = side * 0.1;
            let first = bones.len();
            bones.extend([
                bone(Some(0), vec3(x, 0.9, 0.0), vec3(x, 0.5, 0.0), 0.07, 9.0, 0.9),
                bone(Some(first), vec3(x, 0.5, 0.0), vec3(x, 0.1, 0.0), 0.05, 5.0, 0.9),
                bone(
                    Some(0),
                    vec3(side * 0.2, 1.45, 0.0),
                    vec3(side * 0.5, 1.45, 0.0),
                    0.05,
                    3.0,
                    1.2,
                ),
            ]);
        }
        bones
    }

    #[test]
    fn muscles_bend_a_held_body_to_the_wanted_pose() {
        let mut bodies = RigidBodies::new(0.2, 1.7);
        let bones = body();
        let mut ragdoll = bodies.add_ragdoll(&bones);
        let now: Vec<_> = bones
            .iter()
            .map(|bone| (bone.place.0, bone.place.1 + Vec3::Y))
            .collect();
        bodies.fall(&mut ragdoll, &now, &now, 0.01);
        let turns: Vec<_> = (0..bones.len())
            .map(|index| {
                let lean = if index == 0 { 0.0 } else { 0.35 };
                now[index].0 * Quat::from_rotation_x(lean) * Quat::from_rotation_z(-lean * 0.5)
            })
            .collect();
        let worst = |bodies: &RigidBodies| {
            let turned = |index: usize| bodies.place(ragdoll.bodies()[index]);
            (0..bones.len())
                .map(|index| {
                    let turn = turned(index).to_scale_rotation_translation().1;
                    turn.angle_between(turns[index])
                })
                .fold(0.0, f32::max)
        };
        for frame in 0..180 {
            bodies.hold(ragdoll.bodies()[0], now[0].0, now[0].1);
            bodies.flex(&ragdoll, &turns, 4000.0);
            if frame == 90 {
                assert!(worst(&bodies) < 0.1, "{}", worst(&bodies));
                bodies.kick(ragdoll.bodies()[1], now[1].1 + Vec3::Y * 0.1, Vec3::Z * 40.0);
            }
            bodies.advance(1.0 / 60.0, None, |_, _| {});
            if frame == 94 {
                assert!(worst(&bodies) > 0.1, "{}", worst(&bodies));
            }
        }
        assert!(worst(&bodies) < 0.1, "{}", worst(&bodies));
        bodies.flex(&ragdoll, &turns, 0.0);
        for _ in 0..120 {
            bodies.hold(ragdoll.bodies()[0], now[0].0, now[0].1);
            bodies.advance(1.0 / 60.0, None, |_, _| {});
        }
        assert!(worst(&bodies) > 0.2, "{}", worst(&bodies));
    }

    fn falling(aside: f32) {
        let mut bodies = RigidBodies::new(0.2, 1.7);
        bodies.add_wall(vec3(0.0, -0.5, 0.0), vec3(20.0, 0.5, 20.0), 0.0);
        bodies.add_wall(vec3(0.0, 0.2, 0.8), vec3(1.0, 0.2, 0.2), 0.0);
        let bones = body();
        let mut ragdoll = bodies.add_ragdoll(&bones);
        bodies.advance(0.05, None, |body, _| panic!("{body} moved"));
        let now: Vec<_> = bones.iter().map(|bone| bone.place).collect();
        let before: Vec<_> = now
            .iter()
            .map(|place| (place.0, place.1 - vec3(aside, 0.0, 0.02)))
            .collect();
        bodies.fall(&mut ragdoll, &now, &before, 0.01);
        let ends = |bodies: &RigidBodies, index: usize| {
            let bone = &bones[index];
            let local = bone.place.0.inverse();
            let place = bodies.place(ragdoll.bodies()[index]);
            move |point: Vec3| place.transform_point3(local * (point - bone.place.1))
        };
        for frame in 0..600 {
            bodies.advance(1.0 / 60.0, None, |_, _| {});
            for (index, bone) in bones.iter().enumerate() {
                let own = ends(&bodies, index);
                assert!(own(bone.middle()).y > bone.radius * 0.6, "{frame} {index}");
                if let Some(parent) = bone.parent {
                    let gap = own(bone.place.1).distance(ends(&bodies, parent)(bone.place.1));
                    assert!(gap < 0.03, "{frame} {index} {gap}");
                }
            }
        }
        let highest = |bodies: &RigidBodies| ends(bodies, 1)(bones[1].end).y;
        assert!(highest(&bodies) < 0.8);
        for body in ragdoll.bodies() {
            assert!(bodies.velocity(*body).length() < 0.02);
        }
        bodies.stow(&mut ragdoll);
        bodies.advance(0.05, None, |body, _| panic!("{body} moved"));
    }

    #[test]
    fn a_body_falls_in_one_piece_and_lies_still() {
        for aside in [0.0, 0.01, -0.015, 0.004, -0.02] {
            falling(aside);
        }
    }
}
