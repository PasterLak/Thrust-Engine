use super::{Place, RigidBodies, STEP, pose, vector};
use rapier3d::prelude::{
    GenericJoint, GenericJointBuilder, ImpulseJointHandle, JointAxesMask, JointAxis, MotorModel,
    RigidBodyBuilder, RigidBodyHandle,
};
use std::f32::consts::PI;
use thrust_core::math::{Quat, Vec3};
use thrust_core::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub enum JointKind {
    Fixed,
    Hinge {
        axis: Vec3,
        limits: Option<[f32; 2]>,
    },
    Slider {
        axis: Vec3,
        limits: Option<[f32; 2]>,
    },
    Ball,
    Spring {
        length: f32,
        stiffness: f32,
        damping: f32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct JointDesc {
    pub body: usize,
    pub other: Option<usize>,
    pub at: Vec3,
    pub other_at: Vec3,
    pub kind: JointKind,
    pub friction: f32,
    pub breaks_at: f32,
    pub collides: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub enum Motor {
    #[default]
    Off,
    Speed {
        goal: f32,
        most: f32,
    },
    Place {
        goal: f32,
        quickness: f32,
        most: f32,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct JointState {
    pub place: f32,
    pub speed: f32,
    pub load: f32,
}

#[derive(Clone)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub(super) struct Joint {
    handle: ImpulseJointHandle,
    ends: [RigidBodyHandle; 2],
    frames: [Place; 2],
    kind: JointKind,
    friction: f32,
    breaks_at: f32,
    whole: bool,
    motor: Motor,
    trim: f32,
}

#[derive(Clone, Default)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub(super) struct Joints {
    list: Vec<Joint>,
    ground: Option<RigidBodyHandle>,
    broken: Vec<usize>,
}

impl JointDesc {
    pub fn to_world(body: usize, at: Vec3, kind: JointKind) -> Self {
        Self {
            body,
            other: None,
            at,
            other_at: at,
            kind,
            friction: 0.0,
            breaks_at: f32::INFINITY,
            collides: false,
        }
    }

    pub fn between(other: usize, body: usize, at: Vec3, kind: JointKind) -> Self {
        Self {
            other: Some(other),
            ..Self::to_world(body, at, kind)
        }
    }
}

impl JointKind {
    fn axis(self) -> Option<(JointAxis, Vec3, Option<[f32; 2]>)> {
        match self {
            Self::Hinge { axis, limits } => Some((JointAxis::AngX, axis, limits)),
            Self::Slider { axis, limits } => Some((JointAxis::LinX, axis, limits)),
            Self::Fixed | Self::Ball | Self::Spring { .. } => None,
        }
    }

    fn check(self) -> Result<()> {
        let bad = |text: &str| Err(Error::new("physics.joint", text));
        match self {
            Self::Spring {
                length,
                stiffness,
                damping,
            } if [length, stiffness, damping].iter().any(|part| !part.is_finite())
                || length < 0.0
                || stiffness <= 0.0
                || damping < 0.0 =>
            {
                bad("a spring needs a stiffness above zero, a length and a damping of at least zero")
            }
            Self::Hinge { axis, .. } | Self::Slider { axis, .. }
                if !axis.is_finite() || axis.length_squared() < 1.0e-8 =>
            {
                bad("the axis has no direction")
            }
            Self::Hinge {
                limits: Some([least, most]),
                ..
            } if ![[-PI, least], [least, most], [most, PI]]
                .iter()
                .all(|[low, high]| low <= high) =>
            {
                bad("the limits of a hinge go up and lie within half a turn to each side")
            }
            Self::Slider {
                limits: Some(limits), ..
            } if !limits.is_sorted() => bad("the limits of a slider go up"),
            _ => Ok(()),
        }
    }

    fn build(self, frames: [Place; 2], collides: bool) -> GenericJoint {
        let locked = match self {
            Self::Fixed => JointAxesMask::LOCKED_FIXED_AXES,
            Self::Hinge { .. } => JointAxesMask::LOCKED_REVOLUTE_AXES,
            Self::Slider { .. } => JointAxesMask::LOCKED_PRISMATIC_AXES,
            Self::Ball => JointAxesMask::LOCKED_SPHERICAL_AXES,
            Self::Spring { .. } => JointAxesMask::empty(),
        };
        let [first, second] = frames.map(|(turn, at)| pose(turn, at));
        let mut joint = GenericJointBuilder::new(locked)
            .contacts_enabled(collides)
            .local_frame1(first)
            .local_frame2(second);
        if let Self::Spring {
            length,
            stiffness,
            damping,
        } = self
        {
            joint = joint
                .coupled_axes(JointAxesMask::LIN_AXES)
                .motor_position(JointAxis::LinX, length, stiffness, damping)
                .motor_model(JointAxis::LinX, MotorModel::ForceBased);
        }
        if let Some((axis, _, Some(limits))) = self.axis() {
            joint = joint.limits(axis, limits);
        }
        joint.build()
    }
}

impl RigidBodies {
    pub fn join(&mut self, desc: &JointDesc) -> Result<usize> {
        desc.kind.check()?;
        if desc.other == Some(desc.body) {
            return Err(Error::new("physics.joint", "a body cannot be joined to itself"));
        }
        let end = |index: usize| {
            let body = self.bodies.get(index).map(|body| (body.handle, body.now));
            body.ok_or_else(|| Error::new("physics.joint", format!("body {index} does not exist")))
        };
        let child = end(desc.body)?;
        let parent = match desc.other {
            Some(other) => end(other)?,
            None => self.solid_ground(),
        };
        let axis = desc.kind.axis().map_or(Vec3::X, |(_, axis, _)| axis.normalize());
        let world = Quat::from_rotation_arc(Vec3::X, axis);
        let frame = |(turn, middle): Place, at: Vec3| {
            let back = turn.inverse();
            (back * world, back * (at - middle))
        };
        let frames = [frame(parent.1, desc.other_at), frame(child.1, desc.at)];
        let ends = [parent.0, child.0];
        let joint = desc.kind.build(frames, desc.collides);
        for end in ends {
            if let Some(body) = self.world.bodies.get_mut(end) {
                body.recompute_mass_properties_from_colliders(&self.world.colliders);
            }
        }
        self.world.integration_parameters.warmstart_joints = true;
        let handle = self.world.impulse_joints.insert(ends[0], ends[1], joint, true);
        self.joints.list.push(Joint {
            handle,
            ends,
            frames,
            kind: desc.kind,
            friction: desc.friction,
            breaks_at: desc.breaks_at,
            whole: true,
            motor: Motor::Off,
            trim: 0.0,
        });
        self.changed = true;
        Ok(self.joints.list.len() - 1)
    }

    pub fn power(&mut self, joint: usize, motor: Motor) {
        let Some(own) = self.joints.list.get_mut(joint).filter(|joint| joint.whole) else {
            return;
        };
        if own.kind.axis().is_none() || own.motor == motor {
            return;
        }
        own.motor = motor;
        let ends = own.ends;
        self.wake_ends(ends);
        self.changed = true;
    }

    pub fn part(&mut self, joint: usize) {
        let Some(own) = self.joints.list.get_mut(joint) else {
            return;
        };
        if std::mem::take(&mut own.whole) {
            self.world.impulse_joints.remove(own.handle, true);
            self.changed = true;
        }
    }

    pub fn joint(&self, joint: usize) -> Option<JointState> {
        let own = self.joints.list.get(joint).filter(|joint| joint.whole)?;
        let first = self.world.bodies.get(own.ends[0])?;
        let second = self.world.bodies.get(own.ends[1])?;
        let place = |state: &rapier3d::prelude::RigidBody, (turn, at): Place| {
            let own = state.position();
            let rotation = Quat::from_array(own.rotation.to_array());
            let middle = Vec3::from_array(own.translation.to_array());
            (rotation * turn, middle + rotation * at)
        };
        let from = place(first, own.frames[0]);
        let to = place(second, own.frames[1]);
        let speed = |state: &rapier3d::prelude::RigidBody, at: Vec3| {
            Vec3::from_array(state.velocity_at_point(vector(at)).to_array())
        };
        let away = to.1 - from.1;
        let moving = speed(second, to.1) - speed(first, to.1);
        let (place, speed) = match own.kind {
            JointKind::Hinge { .. } => {
                let bend = from.0.inverse() * to.0;
                let spin = second.angvel() - first.angvel();
                let angle = 2.0 * bend.x.atan2(bend.w);
                let angle = (angle + PI).rem_euclid(2.0 * PI) - PI;
                (angle, Vec3::from_array(spin.to_array()).dot(from.0 * Vec3::X))
            }
            JointKind::Slider { .. } => (away.dot(from.0 * Vec3::X), moving.dot(from.0 * Vec3::X)),
            JointKind::Spring { .. } => (away.length(), moving.dot(away.normalize_or_zero())),
            JointKind::Fixed | JointKind::Ball => (0.0, 0.0),
        };
        Some(JointState {
            place,
            speed,
            load: self.load(own),
        })
    }

    pub fn take_broken(&mut self) -> impl Iterator<Item = usize> + '_ {
        self.joints.broken.drain(..)
    }

    fn load(&self, joint: &Joint) -> f32 {
        let Some(state) = self.world.impulse_joints.get(joint.handle) else {
            return 0.0;
        };
        let part = self.world.integration_parameters.num_solver_iterations as f32 / STEP;
        let sides = [JointAxis::LinX, JointAxis::LinY, JointAxis::LinZ].map(|axis| {
            let limit = state.data.limits(axis).map_or(0.0, |limit| limit.impulse);
            let motor = state.data.motor(axis).map_or(0.0, |motor| motor.impulse);
            state.impulses[axis as usize] + limit + motor
        });
        Vec3::from_array(sides).length() * part
    }

    pub(super) fn strain_joints(&mut self) {
        for index in 0..self.joints.list.len() {
            let joint = &self.joints.list[index];
            if joint.whole && joint.breaks_at.is_finite() && self.load(joint) > joint.breaks_at {
                self.part(index);
                self.joints.broken.push(index);
            }
        }
    }

    fn solid_ground(&mut self) -> (RigidBodyHandle, Place) {
        let world = &mut self.world;
        let handle = *self
            .joints
            .ground
            .get_or_insert_with(|| world.bodies.insert(RigidBodyBuilder::fixed()));
        let place = world.bodies.get(handle).map(|state| {
            let at = Vec3::from_array(state.translation().to_array());
            (Quat::IDENTITY, at)
        });
        (handle, place.unwrap_or((Quat::IDENTITY, Vec3::ZERO)))
    }
}

mod motors;
#[cfg(test)]
mod tests;
