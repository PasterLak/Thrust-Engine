use super::RigidBodies;
use rapier3d::prelude::PhysicsWorld;

fn copy(world: &PhysicsWorld) -> PhysicsWorld {
    PhysicsWorld {
        gravity: world.gravity,
        integration_parameters: world.integration_parameters,
        islands: world.islands.clone(),
        broad_phase: world.broad_phase.clone(),
        narrow_phase: world.narrow_phase.clone(),
        bodies: world.bodies.clone(),
        colliders: world.colliders.clone(),
        impulse_joints: world.impulse_joints.clone(),
        multibody_joints: world.multibody_joints.clone(),
        soft_bodies: world.soft_bodies.clone(),
        ccd_solver: world.ccd_solver.clone(),
        ..PhysicsWorld::default()
    }
}

impl Clone for RigidBodies {
    fn clone(&self) -> Self {
        Self {
            world: copy(&self.world),
            bodies: self.bodies.clone(),
            surroundings: self.surroundings,
            pushers: self.pushers.clone(),
            breakables: self.breakables.clone(),
            vehicles: self.vehicles.clone(),
            softs: self.softs.clone(),
            ropes: self.ropes.clone(),
            crossings: self.crossings.clone(),
            waters: self.waters.clone(),
            fields: self.fields.clone(),
            swell: self.swell.clone(),
            dips: self.dips.clone(),
            joints: self.joints.clone(),
            zones: self.zones.clone(),
            crew: self.crew.clone(),
            ..*self
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use crate::{BodyDesc, Hold, RigidBodies, RopeDesc, Shape, Terrain};
    use thrust_core::math::{Quat, Vec3, vec3};

    pub fn scene() -> RigidBodies {
        let mut bodies = RigidBodies::new(0.3, 1.7);
        bodies.add_terrain(&Terrain {
            heights: &[0.0; 32 * 32],
            columns: 32,
            origin: vec3(-15.5, 0.0, -15.5),
            spacing: 1.0,
        });
        let corners = [-0.2f32, 0.2].map(|x| [-0.2f32, 0.2].map(|y| [-0.2f32, 0.2].map(|z| vec3(x, y, z))));
        let corners: Vec<Vec3> = corners.into_iter().flatten().flatten().collect();
        let cube = Shape::hull(corners.iter().copied());
        let ball = Shape::ball(Vec3::ZERO, 0.2);
        for index in 0..24 {
            let shape = cube.as_ref().filter(|_| index % 3 > 0).unwrap_or(&ball);
            let desc = BodyDesc {
                rotation: Quat::from_rotation_y(index as f32 * 0.3),
                position: vec3((index % 4) as f32 * 0.37, 0.5 + index as f32 * 0.3, 0.0),
                mass: 1.0,
                friction: 0.6,
                bounce: 0.2,
                drag: 0.1,
                buoyancy: 0.0,
            };
            bodies.add(shape, desc);
        }
        bodies.add_rope(&RopeDesc {
            holds: [Hold::Place, Hold::Body(5)],
            ends: [vec3(0.0, 6.0, 0.0), vec3(0.4, 2.0, 0.0)],
            ..RopeDesc::default()
        });
        bodies
    }

    pub fn run(bodies: &mut RigidBodies, frames: usize) -> Vec<(usize, [u32; 12])> {
        let mut seen = Vec::new();
        for frame in 0..frames {
            let feet = vec3(frame as f32 * 0.03 - 1.0, 0.0, 0.0);
            bodies.advance(1.0 / 60.0, Some(feet), |index, place| {
                seen.push((index, place.to_cols_array().map(f32::to_bits)));
            });
        }
        seen
    }

    #[test]
    fn a_copy_goes_on_bit_by_bit_like_its_original() {
        let mut bodies = scene();
        for frames in [40, 90] {
            run(&mut bodies, frames);
            let mut copy = bodies.clone();
            let ahead = run(&mut bodies.clone(), 120);
            assert!(ahead.len() > 200);
            assert!(run(&mut copy, 120) == ahead);
            assert!(run(&mut bodies, 120) == ahead);
        }
    }
}
