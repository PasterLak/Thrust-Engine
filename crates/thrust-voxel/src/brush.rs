use thrust_core::math::{DVec3, Quat, Vec3};

#[derive(Clone, Copy, Debug)]
pub enum Brush {
    Ball { center: DVec3, radius: f32 },
    Capsule { ends: [DVec3; 2], radius: f32 },
    Block { center: DVec3, half: Vec3, turn: Quat },
}

impl Brush {
    pub fn distance(&self, place: DVec3) -> f32 {
        match *self {
            Self::Ball { center, radius } => (place - center).length() as f32 - radius,
            Self::Capsule { ends, radius } => {
                let (way, from) = (ends[1] - ends[0], place - ends[0]);
                let along = from.dot(way) / way.length_squared().max(1e-12);
                (from - way * along.clamp(0.0, 1.0)).length() as f32 - radius
            }
            Self::Block { center, half, turn } => {
                let beyond = (turn.inverse() * (place - center).as_vec3()).abs() - half;
                beyond.max(Vec3::ZERO).length() + beyond.max_element().min(0.0)
            }
        }
    }

    pub fn bounds(&self) -> [DVec3; 2] {
        let (low, high, reach) = match *self {
            Self::Ball { center, radius } => (center, center, f64::from(radius)),
            Self::Capsule { ends, radius } => (ends[0].min(ends[1]), ends[0].max(ends[1]), f64::from(radius)),
            Self::Block { center, half, .. } => (center, center, f64::from(half.length())),
        };
        [low - DVec3::splat(reach), high + DVec3::splat(reach)]
    }
}
