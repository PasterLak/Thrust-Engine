use thrust_core::math::Affine3A;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Board {
    pub transform: Affine3A,
    pub size: [f32; 2],
    pub opacity: f32,
}

impl Default for Board {
    fn default() -> Self {
        Self {
            transform: Affine3A::IDENTITY,
            size: [1.0; 2],
            opacity: 1.0,
        }
    }
}
