use thrust_core::math::Vec2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub min: Vec2,
    pub max: Vec2,
}

impl Rect {
    pub fn new(min: Vec2, max: Vec2) -> Self {
        Self { min, max }
    }

    pub fn around(center: Vec2, half: Vec2) -> Self {
        Self {
            min: center - half,
            max: center + half,
        }
    }

    #[inline]
    pub fn center(&self) -> Vec2 {
        (self.min + self.max) * 0.5
    }

    #[inline]
    pub fn half(&self) -> Vec2 {
        (self.max - self.min) * 0.5
    }

    #[inline]
    pub fn overlaps(&self, other: &Self) -> bool {
        (self.min.cmple(other.max) & other.min.cmple(self.max)).all()
    }

    #[inline]
    pub fn contains_point(&self, point: Vec2) -> bool {
        (self.min.cmple(point) & point.cmple(self.max)).all()
    }

    #[inline]
    pub fn distance_squared(&self, point: Vec2) -> f32 {
        point.distance_squared(point.clamp(self.min, self.max))
    }

    #[inline]
    pub fn is_crossed(&self, from: Vec2, to: Vec2) -> bool {
        let half = self.half();
        let along = (to - from) * 0.5;
        let middle = (from + to) * 0.5 - self.center();
        let reach = along.abs();
        middle.abs().cmple(half + reach).all()
            && along.perp_dot(middle).abs() <= half.x * reach.y + half.y * reach.x + 1e-6
    }
}
