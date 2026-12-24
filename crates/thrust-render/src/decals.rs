use crate::live::{Slots, limit, unknown};
use crate::scene::SceneDesc;
use crate::tree::{Bounds, LampNode, Tree};
use thrust_asset::encode_normal;
use thrust_core::Result;
use thrust_core::bytemuck::{Pod, Zeroable, cast_slice};
use thrust_core::math::{Affine3A, Vec3, Vec3A};
use thrust_gpu::{BufferId, Commands, Gpu};

pub(crate) const MAX_DECALS: usize = 1024;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Decal {
    pub transform: Affine3A,
    pub material: usize,
    pub opacity: f32,
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct DecalRecord {
    rows: [[f32; 4]; 3],
    material: u32,
    opacity: f32,
    axis: u32,
    side: u32,
}

pub(crate) struct Decals {
    records: Vec<DecalRecord>,
    places: Vec<Option<Bounds>>,
    bounds: Vec<Option<Bounds>>,
    slots: Slots,
    tree: Tree,
    changed: bool,
    pub buffer: BufferId,
    pub nodes: BufferId,
}

impl DecalRecord {
    fn new(decal: &Decal) -> Self {
        let inverse = decal.transform.inverse();
        let row = |axis: usize| {
            let turned = inverse.matrix3.row(axis);
            [turned.x, turned.y, turned.z, inverse.translation[axis]]
        };
        let direction = |axis: Vec3A| encode_normal(axis.normalize_or(Vec3A::Z).to_array());
        Self {
            rows: [row(0), row(1), row(2)],
            material: decal.material as u32,
            opacity: decal.opacity.clamp(0.0, 1.0),
            axis: direction(decal.transform.matrix3.z_axis),
            side: direction(decal.transform.matrix3.x_axis),
        }
    }
}

impl Decal {
    fn bounds(&self) -> Option<Bounds> {
        let matrix = self.transform.matrix3;
        let reach = (matrix.x_axis.abs() + matrix.y_axis.abs() + matrix.z_axis.abs()) * 0.5;
        let center = self.transform.translation;
        let sound = matrix.determinant().abs() > 1e-12 && center.is_finite() && reach.is_finite();
        sound.then(|| Bounds {
            low: Vec3::from(center - reach),
            high: Vec3::from(center + reach),
        })
    }
}

impl Decals {
    pub fn new(gpu: &mut Gpu, desc: &SceneDesc) -> Result<Self> {
        let loaded = desc.decals.len();
        let capacity = loaded + desc.room.decals;
        if capacity > MAX_DECALS {
            return Err(limit(&format!("more than {MAX_DECALS} decals")));
        }
        let bytes = |count: usize, size: usize| vec![0u8; count.max(1) * size];
        let mut decals = Self {
            buffer: gpu.create_buffer_with(&bytes(capacity, size_of::<DecalRecord>()))?,
            nodes: gpu.create_buffer_with(&bytes(capacity * 2, size_of::<LampNode>()))?,
            records: vec![DecalRecord::zeroed(); capacity],
            places: vec![None; capacity],
            bounds: vec![None; capacity],
            slots: Slots::new(loaded, desc.room.decals),
            tree: Tree::new(capacity),
            changed: false,
        };
        for (index, decal) in desc.decals.iter().enumerate() {
            decals.write(index, decal);
        }
        decals.prepare();
        decals.changed = loaded > 0;
        Ok(decals)
    }

    fn write(&mut self, index: usize, decal: &Decal) {
        self.records[index] = DecalRecord::new(decal);
        self.places[index] = decal.bounds();
        self.show(index);
    }

    fn show(&mut self, index: usize) {
        let visible = self.records[index].opacity > 0.0;
        self.bounds[index] = self.places[index].filter(|_| visible);
        self.changed = true;
    }

    fn place(&self, id: usize) -> Option<usize> {
        if id < self.slots.first() {
            return Some(id);
        }
        self.slots.find(id).map(|slot| self.slots.first() + slot)
    }

    pub fn set(&mut self, id: usize, opacity: f32) -> Result<()> {
        let index = self.place(id).ok_or_else(|| unknown("decal"))?;
        self.records[index].opacity = opacity.clamp(0.0, 1.0);
        self.show(index);
        Ok(())
    }

    pub fn add(&mut self, decal: &Decal) -> Result<usize> {
        let (slot, id) = self.slots.take().ok_or_else(|| limit("more decals"))?;
        self.write(self.slots.first() + slot, decal);
        Ok(id)
    }

    pub fn remove(&mut self, id: usize) -> Result<()> {
        let slot = self.slots.find(id).ok_or_else(|| unknown("decal"))?;
        let index = self.slots.first() + slot;
        self.records[index].opacity = 0.0;
        self.show(index);
        self.slots.give(slot);
        Ok(())
    }

    pub fn prepare(&mut self) {
        if self.changed {
            self.tree.build(&self.bounds);
        }
    }

    pub fn node_count(&self) -> u32 {
        self.tree.nodes().len() as u32
    }

    pub fn upload(&mut self, commands: &mut Commands<'_>) -> Result<()> {
        if std::mem::take(&mut self.changed) {
            commands.write_buffer(self.buffer, cast_slice(&self.records))?;
            commands.update_buffer(self.nodes, cast_slice(self.tree.nodes()))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_core::math::{Quat, vec3};

    #[test]
    fn the_box_of_a_turned_decal_holds_its_corners() {
        let transform = Affine3A::from_scale_rotation_translation(
            vec3(2.0, 1.0, 0.4),
            Quat::from_rotation_y(0.7),
            vec3(3.0, 1.0, -2.0),
        );
        let decal = Decal {
            transform,
            material: 0,
            opacity: 1.0,
        };
        let bounds = decal.bounds().unwrap();
        let record = DecalRecord::new(&decal);
        for corner in 0..8 {
            let sign = |bit: u32| if corner >> bit & 1 == 0 { -0.499 } else { 0.499 };
            let local = vec3(sign(0), sign(1), sign(2));
            let place = transform.transform_point3(local);
            assert!(place.cmpge(bounds.low).all() && place.cmple(bounds.high).all());
            for (axis, row) in record.rows.iter().enumerate() {
                let back = place.dot(vec3(row[0], row[1], row[2])) + row[3];
                assert!((back - local[axis]).abs() < 1e-4);
            }
        }
        let flat = Decal {
            transform: Affine3A::from_scale(vec3(1.0, 1.0, 0.0)),
            ..decal
        };
        assert!(flat.bounds().is_none());
    }
}
