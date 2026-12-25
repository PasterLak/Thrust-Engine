use super::{CASTS, OWN, SEEN, SKINNED, World};
use crate::actors::{matrix_rows, stretch};
use crate::backend::Backend;
use thrust_core::math::{Affine3A, Vec3};

pub(crate) struct Look {
    pub mesh: usize,
    pub motion: [f32; 4],
    pub skinned: bool,
}

impl<B: Backend> World<B> {
    pub fn dress(&mut self, index: usize, look: &Look, matrix: &Affine3A) {
        let own = SEEN | CASTS;
        let state = own | own << OWN | if look.skinned { SKINNED } else { 0 };
        if self.states[index] != state || self.meshes[index] != look.mesh as u32 {
            self.stir(index);
            self.states[index] = state;
            self.meshes[index] = look.mesh as u32;
            self.spheres[index][3] = -1.0;
        }
        let rows = matrix_rows(matrix);
        let record = &mut self.records[index];
        if record.rows != rows || record.motion != look.motion {
            (record.rows, record.motion) = (rows, look.motion);
            self.changed.push(index as u32);
            if self.changed.len() == self.changed.capacity() {
                self.changed.sort_unstable();
                self.changed.dedup();
            }
        }
        self.count = self.count.max(index + 1);
    }

    pub fn fit(&mut self, index: usize, center: Vec3, radius: f32) {
        let matrix = self.matrix(index);
        let [x, y, z] = matrix.transform_point3(center).to_array();
        let sphere = [x, y, z, radius * stretch(&matrix)];
        if self.spheres[index] != sphere {
            if self.spheres[index][3] >= 0.0 {
                self.stir(index);
            }
            self.spheres[index] = sphere;
            self.stir(index);
        }
    }

    pub fn undress(&mut self, index: usize) {
        if self.states[index] != 0 {
            self.stir(index);
            self.states[index] = 0;
        }
    }
}
