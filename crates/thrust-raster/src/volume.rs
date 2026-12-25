use thrust_core::math::{Mat4, Vec3, Vec4};

#[derive(Clone, Copy)]
pub(crate) struct Volume {
    sides: [Vec4; 4],
    front: Vec4,
    reach: f32,
    pub smallest: f32,
    pub shadow: bool,
}

impl Volume {
    pub fn new([front, a, b, c, d]: [Vec4; 5], smallest: f32, shadow: bool) -> Self {
        let sides = Mat4::from_cols(a, b, c, d).transpose();
        Self {
            sides: [sides.x_axis, sides.y_axis, sides.z_axis, sides.w_axis],
            front,
            reach: f32::INFINITY,
            smallest,
            shadow,
        }
    }

    #[inline]
    pub fn touches(&self, center: Vec3, radius: f32) -> bool {
        let [x, y, z, w] = self.sides;
        let sides = x * center.x + y * center.y + z * center.z + w;
        let front = self.front;
        let ahead = front.x * center.x + front.y * center.y + front.z * center.z + front.w;
        sides.cmpgt(Vec4::splat(-radius)).all() & (ahead > -radius) & (ahead < self.reach + radius)
    }

    pub fn shift(&mut self, way: Vec3) {
        let [x, y, z, w] = &mut self.sides;
        *w += *x * way.x + *y * way.y + *z * way.z;
        self.front.w += self.front.truncate().dot(way);
    }

    pub fn casting(self, smallest: f32, reach: f32) -> Self {
        Self {
            reach,
            smallest,
            shadow: true,
            ..self
        }
    }

    pub fn before(self, plane: Vec4) -> Self {
        Self { front: plane, ..self }
    }
}
