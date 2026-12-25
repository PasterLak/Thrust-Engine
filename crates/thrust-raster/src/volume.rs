use thrust_core::math::{Mat4, Vec3, Vec4};

#[derive(Clone, Copy)]
pub(crate) struct Volume {
    sides: [Vec4; 4],
    front: Vec4,
    reach: f32,
    pub smallest: f32,
    pub shadow: bool,
}

pub(crate) struct WideVolume {
    planes: [[Vec4; 4]; 4],
    front: [Vec4; 4],
    reach: Vec4,
}

impl WideVolume {
    #[inline]
    pub fn touches(&self, [x, y, z]: [Vec4; 3], radius: Vec4) -> u32 {
        let away = |[a, b, c, d]: &[Vec4; 4]| *a * x + *b * y + *c * z + *d;
        let least = -radius;
        let inside = |plane| away(plane).cmpgt(least);
        let [a, b, c, d] = &self.planes;
        let ahead = away(&self.front);
        let sides = inside(a) & inside(b) & inside(c) & inside(d);
        (sides & ahead.cmpgt(least) & ahead.cmplt(self.reach + radius)).bitmask()
    }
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

    pub fn wide(&self) -> WideVolume {
        let [x, y, z, w] = self.sides.map(|part| part.to_array());
        let side = |side: usize| [x[side], y[side], z[side], w[side]].map(Vec4::splat);
        WideVolume {
            planes: [side(0), side(1), side(2), side(3)],
            front: self.front.to_array().map(Vec4::splat),
            reach: Vec4::splat(self.reach),
        }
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
