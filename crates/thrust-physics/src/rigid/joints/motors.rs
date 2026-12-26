use super::Motor;
use crate::rigid::{RigidBodies, STEP};
use rapier3d::prelude::{MotorModel, RigidBodyHandle};

const FIRM: f32 = 1.0e6;
const LEARNING: f32 = 0.05;
const FORGETTING: f32 = 0.9;
const STILL: f32 = 1.0e-3;

impl RigidBodies {
    pub(super) fn wake_ends(&mut self, ends: [RigidBodyHandle; 2]) {
        for end in ends {
            if let Some(body) = self.world.bodies.get_mut(end) {
                body.wake_up(true);
            }
        }
    }

    pub(in crate::rigid) fn run_joints(&mut self) {
        for index in 0..self.joints.list.len() {
            let own = &self.joints.list[index];
            if own.whole && own.kind.axis().is_some() && (own.motor != Motor::Off || own.friction > 0.0) {
                self.run_joint(index);
            }
        }
    }

    fn run_joint(&mut self, index: usize) {
        let Some(now) = self.joint(index) else {
            return;
        };
        let own = &mut self.joints.list[index];
        let (goal, most) = match own.motor {
            Motor::Off => (0.0, own.friction),
            Motor::Speed { goal, most } => (goal, most),
            Motor::Place {
                goal,
                quickness,
                most,
            } => ((goal - now.place) * quickness.min(0.5 / STEP), most),
        };
        let handle = self.world.impulse_joints.get_mut(own.handle, false);
        let (Some((axis, ..)), Some(joint)) = (own.kind.axis(), handle) else {
            return;
        };
        let part = self.world.integration_parameters.num_solver_iterations as f32 / STEP;
        let used = joint.data.motor(axis).map_or(0.0, |motor| motor.impulse.abs());
        let is_free = used * part < most * 0.99;
        if is_free {
            own.trim += (goal - now.speed) * LEARNING;
        } else {
            own.trim *= FORGETTING;
        }
        joint.data.set_motor_velocity(axis, goal + own.trim, FIRM);
        joint.data.set_motor_model(axis, MotorModel::ForceBased);
        joint.data.set_motor_max_force(axis, most);
        let ends = own.ends;
        if goal.abs() > STILL && is_free {
            self.wake_ends(ends);
        }
    }
}
