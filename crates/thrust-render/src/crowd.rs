use crate::guides::{GuideRecord, Shape, matrix_rows};
use thrust_core::bytemuck::Zeroable;
use thrust_core::math::Affine3A;
use thrust_scene::MeshId;

pub const NEUTRAL_TINT: [u8; 4] = [128; 4];

const SOLID: u32 = 1 << 24;

pub struct Crowd<'a> {
    records: &'a mut [GuideRecord],
    shapes: &'a [Option<Shape>],
    guises: &'a [Shape],
    used: &'a mut usize,
}

impl<'a> Crowd<'a> {
    pub(crate) fn new(
        records: &'a mut [GuideRecord],
        (shapes, guises): (&'a [Option<Shape>], &'a [Shape]),
        used: &'a mut usize,
    ) -> Self {
        Self {
            records,
            shapes,
            guises,
            used,
        }
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    pub fn place(&mut self, member: usize, mesh: MeshId, transform: &Affine3A, tint: [u8; 4]) {
        if let Some(Some(shape)) = self.shapes.get(mesh.0) {
            self.show(member, *shape, transform, tint);
        }
    }

    pub fn wear(&mut self, member: usize, guise: usize, transform: &Affine3A, tint: [u8; 4]) {
        if let Some(shape) = self.guises.get(guise) {
            self.show(member, *shape, transform, tint);
        }
    }

    fn show(&mut self, member: usize, (blas, geometry): (u64, u32), transform: &Affine3A, tint: [u8; 4]) {
        let Some(record) = self.records.get_mut(member) else {
            return;
        };
        let now = matrix_rows(transform);
        if record.blas == 0 {
            record.before = now;
        }
        record.now = now;
        record.packed = geometry | SOLID;
        record.tint = tint;
        record.blas = blas;
    }

    pub fn trim(&mut self, members: usize) {
        *self.used = members.min(self.records.len());
    }

    pub fn hide(&mut self, member: usize) {
        if let Some(record) = self.records.get_mut(member) {
            *record = GuideRecord::zeroed();
        }
    }
}

pub fn paint([red, green, blue, tinted]: [u8; 4], roughness: u8, metal: u8) -> [f32; 2] {
    let color = u32::from(red) | u32::from(green) << 8 | u32::from(blue) << 16;
    let rest = u32::from(tinted) | u32::from(roughness) << 8 | u32::from(metal) << 16;
    [color as f32, rest as f32]
}

pub fn layers(weights: [f32; 8]) -> [f32; 2] {
    let total: f32 = weights.iter().sum::<f32>().max(1e-4);
    let steps = weights.map(|weight| (weight / total * 63.0).round() as u32);
    let word = |steps: &[u32]| steps.iter().rev().fold(0, |word, step| word << 6 | step) as f32;
    [word(&steps[..4]), word(&steps[4..])]
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_core::math::Vec3;

    #[test]
    fn members_take_a_mesh_and_keep_their_last_place() {
        let mut records = vec![GuideRecord::zeroed(); 2];
        let shapes = [Some((100, 0)), Some((200, 3))];
        let at = |x: f32| Affine3A::from_translation(Vec3::X * x);
        let mut used = 2;
        let mut crowd = Crowd::new(&mut records, (&shapes, &[(300, 9)]), &mut used);
        crowd.place(1, MeshId(1), &at(2.0), NEUTRAL_TINT);
        crowd.place(1, MeshId(0), &at(3.0), [1, 2, 3, 4]);
        crowd.place(5, MeshId(0), &at(9.0), NEUTRAL_TINT);
        assert_eq!((records[1].before[3], records[1].now[3]), (2.0, 3.0));
        assert_eq!((records[1].packed, records[1].blas), (SOLID, 100));
        let mut crowd = Crowd::new(&mut records, (&shapes, &[(300, 9)]), &mut used);
        crowd.wear(1, 1, &at(9.0), NEUTRAL_TINT);
        assert_eq!(crowd.records[1].blas, 100);
        crowd.wear(1, 0, &at(4.0), NEUTRAL_TINT);
        assert_eq!((crowd.records[1].blas, crowd.records[1].packed), (300, SOLID | 9));
        assert_eq!((crowd.records[1].before[3], crowd.records[1].now[3]), (2.0, 4.0));
        crowd.hide(1);
        crowd.trim(5);
        assert_eq!(*crowd.used, 2);
        crowd.trim(1);
        assert_eq!(used, 1);
        assert_eq!((records[1].packed, records[1].blas), (0, 0));
    }

    #[test]
    fn layers_share_two_floats() {
        let [low, high] = layers([1.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 1.0]);
        assert_eq!(low as u32, 16 | 32 << 18);
        assert_eq!(high as u32, 16 << 18);
    }

    #[test]
    fn paint_is_exact_in_floats() {
        let [color, rest] = paint([255, 254, 253, 252], 251, 250);
        assert_eq!(color as u32, 0x00fd_feff);
        assert_eq!(rest as u32, 0x00fa_fbfc);
    }
}
