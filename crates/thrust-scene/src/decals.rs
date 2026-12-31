use crate::MaterialId;
use thrust_core::math::Affine3A;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Decal {
    pub transform: Affine3A,
    pub material: MaterialId,
    pub opacity: f32,
}
