use thrust_core::math::{Affine3A, Quat, Vec3};
use thrust_ecs::{Component, Entity, World};
use thrust_reflect::reflect;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: f32,
}
reflect!(struct Pose { position, rotation, scale });
impl Component for Pose {}

impl Default for Pose {
    fn default() -> Self {
        Self::at(Vec3::ZERO)
    }
}

impl Pose {
    pub fn at(position: Vec3) -> Self {
        Self {
            position,
            rotation: Quat::IDENTITY,
            scale: 1.0,
        }
    }

    pub fn of(transform: &Affine3A) -> Self {
        let (scale, rotation, position) = transform.to_scale_rotation_translation();
        Self {
            position,
            rotation,
            scale: scale.max_element(),
        }
    }

    pub fn transform(&self) -> Affine3A {
        Affine3A::from_scale_rotation_translation(Vec3::splat(self.scale), self.rotation, self.position)
    }

    pub fn between(&self, next: &Self, part: f32) -> Self {
        Self {
            position: self.position.lerp(next.position, part),
            rotation: self.rotation.slerp(next.rotation, part),
            scale: self.scale + (next.scale - self.scale) * part,
        }
    }

    pub fn carry(&self, child: &Self) -> Self {
        Self {
            position: self.position + self.rotation * (child.position * self.scale),
            rotation: (self.rotation * child.rotation).normalize(),
            scale: self.scale * child.scale,
        }
    }

    pub fn in_world(world: &World, entity: Entity) -> Option<Self> {
        let mut pose = *world.get::<Self>(entity)?;
        let mut above = world.parent(entity);
        while let Some(parent) = above {
            if let Some(carrier) = world.get::<Self>(parent) {
                pose = carrier.carry(&pose);
            }
            above = world.parent(parent);
        }
        Some(pose)
    }
}
