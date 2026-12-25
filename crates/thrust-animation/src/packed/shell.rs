use thrust_asset::{Influence, Mesh, MorphDelta, Skeleton};
use thrust_core::math::{Affine3A, Vec3};

#[derive(Clone, Copy, Debug)]
pub(super) struct Skin {
    low: Vec3,
    high: Vec3,
}

#[derive(Clone, Debug)]
pub struct Shell {
    pub(super) boxes: Vec<Skin>,
    pub(super) morphs: Vec<f32>,
}

impl Skin {
    pub const NONE: Self = Self {
        low: Vec3::INFINITY,
        high: Vec3::NEG_INFINITY,
    };

    pub fn hold(&mut self, place: Vec3) {
        self.low = self.low.min(place);
        self.high = self.high.max(place);
    }

    fn corners(&self) -> impl Iterator<Item = Vec3> + use<> {
        let ends = [self.low, self.high];
        let count = if self.low.x > self.high.x { 0 } else { 8 };
        (0..count).map(move |index: usize| {
            Vec3::new(ends[index & 1].x, ends[index >> 1 & 1].y, ends[index >> 2 & 1].z)
        })
    }

    pub fn include(&mut self, other: &Self, matrix: &Affine3A) {
        for corner in other.corners() {
            self.hold(matrix.transform_point3(corner));
        }
    }

    pub fn gap(&self, a: &Affine3A, b: &Affine3A) -> f32 {
        let gaps = self
            .corners()
            .map(|corner| a.transform_point3(corner).distance(b.transform_point3(corner)));
        gaps.fold(0.0, f32::max)
    }
}

impl Shell {
    pub fn new(skeleton: &Skeleton) -> Self {
        Self {
            boxes: vec![Skin::NONE; skeleton.joints.len()],
            morphs: vec![0.0; skeleton.morphs.len()],
        }
    }

    pub fn add(&mut self, skeleton: &Skeleton, mesh: &Mesh, influences: &[Influence]) {
        for (vertex, influence) in mesh.vertices.iter().zip(influences) {
            for (bind, weight) in influence.binds.iter().zip(influence.weights) {
                if weight > 0 {
                    let bind = &skeleton.binds[usize::from(*bind)];
                    let place = bind.inverse.transform_point3(vertex.position.into());
                    self.boxes[bind.joint].hold(place);
                }
            }
        }
    }

    pub fn add_morphs(&mut self, first: usize, morphs: &[Vec<MorphDelta>]) {
        for (reach, morph) in self.morphs[first..].iter_mut().zip(morphs) {
            let moved = morph.iter().map(|delta| Vec3::from(delta.position).length());
            *reach = moved.fold(*reach, f32::max);
        }
    }
}
