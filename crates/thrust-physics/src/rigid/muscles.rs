use super::{Place, pose};
use rapier3d::prelude::{
    GenericJointBuilder, ImpulseJointHandle, ImpulseJointSet, JointAxesMask, JointAxis, RigidBodyHandle,
    SphericalJointBuilder,
};
use thrust_core::math::{Quat, Vec3};

const NEAR: f32 = 1.15;
const DAMPING: f32 = 1.4;
const BENDS: [JointAxis; 3] = [JointAxis::AngX, JointAxis::AngY, JointAxis::AngZ];

#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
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
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub(super) struct Muscle {
    handle: ImpulseJointHandle,
    bones: [usize; 2],
    frames: [Quat; 2],
    friction: f32,
}

impl Bone {
    pub(super) fn middle(&self) -> Vec3 {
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

pub(super) fn join(joints: &mut ImpulseJointSet, bones: &[Bone], handles: &[RigidBodyHandle]) -> Vec<Muscle> {
    let mut muscles = Vec::with_capacity(bones.len());
    for (index, bone) in bones.iter().enumerate() {
        let child = handles[index];
        for (other, before) in bones[..index].iter().enumerate() {
            if bone.parent != Some(other) && bone.meets(before) {
                let pass = GenericJointBuilder::new(JointAxesMask::empty()).contacts_enabled(false);
                joints.insert(handles[other], child, pass.build(), false);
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
        muscles.push(Muscle {
            handle: joints.insert(handles[parent], child, joint.build(), false),
            bones: [parent, index],
            frames: [parent, index].map(|bone| bones[bone].place.0.inverse() * world),
            friction: bone.friction,
        });
    }
    muscles
}

pub(super) fn flex(joints: &mut ImpulseJointSet, muscles: &[Muscle], turns: &[Quat], strength: f32) {
    let damping = DAMPING * strength.sqrt();
    for muscle in muscles {
        let Some(joint) = joints.get_mut(muscle.handle, strength > 0.0) else {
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

pub(super) fn turning(now: &Place, before: &Place, delta: f32) -> Vec3 {
    let turned = now.0 * before.0.inverse();
    let turned = if turned.w < 0.0 { -turned } else { turned };
    turned.normalize().to_scaled_axis() / delta
}
