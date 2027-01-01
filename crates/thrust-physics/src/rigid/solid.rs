use super::soft::touch::plain;
use super::{RigidBodies, vector};
use rapier3d::prelude::{Collider, ColliderBuilder, ColliderHandle, TriMeshFlags};
use std::sync::Arc;
use thrust_core::math::Vec3;
use thrust_core::{Error, Result};
use thrust_spatial::{DistanceField, FieldDesc};

#[derive(Debug)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct SolidGround(ColliderHandle);

#[derive(Clone, Default)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub(super) struct Fields(Vec<Option<Arc<DistanceField>>>);

impl Fields {
    pub fn of(&self, collider: &Collider) -> Option<&DistanceField> {
        let slot = (collider.user_data as usize).checked_sub(1)?;
        self.0.get(slot)?.as_deref()
    }

    fn keep(&mut self, field: DistanceField) -> u128 {
        let slot = self.0.iter().position(Option::is_none).unwrap_or(self.0.len());
        if slot == self.0.len() {
            self.0.push(None);
        }
        self.0[slot] = Some(Arc::new(field));
        slot as u128 + 1
    }

    fn drop_of(&mut self, collider: &Collider) {
        let slot = (collider.user_data as usize).checked_sub(1);
        if let Some(field) = slot.and_then(|slot| self.0.get_mut(slot)) {
            *field = None;
        }
    }
}

impl RigidBodies {
    pub fn add_solid(
        &mut self,
        position: Vec3,
        points: impl IntoIterator<Item = Vec3>,
        triangles: Vec<[u32; 3]>,
    ) -> Result<SolidGround> {
        let points = points.into_iter().map(vector).collect();
        let solid = ColliderBuilder::trimesh_with_flags(points, triangles, TriMeshFlags::FIX_INTERNAL_EDGES)
            .map_err(|error| Error::new("physics.solid", error.to_string()))?;
        self.stir_all();
        let solid = solid.translation(vector(position)).friction(0.9);
        Ok(SolidGround(self.world.colliders.insert(solid)))
    }

    pub fn measure_solid(&mut self, solid: &SolidGround, desc: &FieldDesc) -> Result<usize> {
        let gone = || Error::new("physics.solid", "the solid ground is not there");
        let collider = self.world.colliders.get_mut(solid.0).ok_or_else(gone)?;
        let mesh = collider.shape().as_trimesh().ok_or_else(gone)?;
        let points: Vec<_> = mesh.vertices().iter().map(|point| plain(*point)).collect();
        let field = DistanceField::new(&points, mesh.indices(), desc)?;
        let bytes = field.bytes();
        self.fields.drop_of(collider);
        collider.user_data = self.fields.keep(field);
        self.stir_all();
        self.wake_waters();
        Ok(bytes)
    }

    pub fn remove_solid(&mut self, solid: SolidGround) {
        let world = &mut self.world;
        if let Some(collider) = world.colliders.get(solid.0) {
            self.fields.drop_of(collider);
        }
        world.colliders.remove(
            solid.0,
            &mut world.islands,
            &mut world.bodies,
            &mut world.soft_bodies,
            true,
        );
        self.stir_all();
    }

    fn stir_all(&mut self) {
        self.changed = true;
        self.wake_softs();
        self.wake_ropes();
    }
}

#[cfg(test)]
mod tests {
    use crate::{Hold, RigidBodies, RopeDesc};
    use thrust_core::math::{Vec3, vec3};

    #[test]
    fn a_rope_lies_on_solid_ground_and_falls_when_it_is_gone() {
        let mut bodies = RigidBodies::new(0.3, 1.7);
        let slope = |x: f32, z: f32| vec3(x, x * 0.05 + (z * 0.8).sin() * 0.1, z);
        let row = 9;
        let points = (0..row * row).map(|at| slope((at % row) as f32 - 4.0, (at / row) as f32 - 4.0));
        let cells = (0..row - 1).flat_map(|z| (0..row - 1).map(move |x| z * row + x));
        let triangles = cells.flat_map(|at| [[at, at + row, at + 1], [at + 1, at + row, at + row + 1]]);
        let triangles = triangles.map(|triangle| triangle.map(|at| at as u32)).collect();
        let ground = bodies.add_solid(Vec3::Y, points, triangles).unwrap();
        let rope = bodies.add_rope(&RopeDesc {
            ends: [vec3(-1.0, 1.4, 0.3), vec3(1.0, 1.4, 0.0)],
            holds: [Hold::Free; 2],
            ..RopeDesc::default()
        });
        let mut line = Vec::new();
        for _ in 0..240 {
            bodies.advance(1.0 / 60.0, None, |_, _| {});
        }
        line.extend(bodies.rope_points(rope));
        for point in &line {
            assert!((0.8..1.25).contains(&point.y), "{point}");
        }
        bodies.remove_solid(ground);
        for _ in 0..60 {
            bodies.advance(1.0 / 60.0, None, |_, _| {});
        }
        assert!(bodies.rope_points(rope).into_iter().all(|point| point.y < -2.0));
    }
}
