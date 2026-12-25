use thrust_core::bytemuck::{Pod, Zeroable};
use thrust_core::math::{Vec2, Vec3, Vec4};

#[derive(Clone, Copy, Pod, Zeroable, Debug)]
#[repr(C)]
pub(crate) struct LampView {
    pub rows: [Vec4; 4],
    pub center: Vec3,
    pub reach: f32,
    pub clearance: f32,
    pub padding: [u32; 3],
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Pyramid {
    pub eye: Vec3,
    pub forward: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub tan: Vec2,
}

impl Pyramid {
    pub fn touches(&self, center: Vec3, radius: f32) -> bool {
        let away = center - self.eye;
        let along = away.dot(self.forward);
        let side =
            |axis: Vec3, tan: f32| away.dot(axis).abs() - along * tan <= radius * (1.0 + tan * tan).sqrt();
        along > -radius && side(self.right, self.tan.x) && side(self.up, self.tan.y)
    }

    pub fn view(&self, near: f32) -> LampView {
        let row = |axis: Vec3| axis.extend(-axis.dot(self.eye));
        let ahead = row(self.forward);
        LampView {
            rows: [
                row(self.right / self.tan.x),
                row(-self.up / self.tan.y),
                Vec4::W * near,
                ahead,
            ],
            center: self.eye,
            reach: 0.0,
            clearance: 0.0,
            padding: [0; 3],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AHEAD: Pyramid = Pyramid {
        eye: Vec3::ZERO,
        forward: Vec3::NEG_Z,
        right: Vec3::X,
        up: Vec3::Y,
        tan: Vec2::new(1.0, 0.5),
    };

    #[test]
    fn a_pyramid_touches_what_it_sees() {
        assert!(AHEAD.touches(Vec3::new(0.0, 0.0, -5.0), 0.1));
        assert!(AHEAD.touches(Vec3::new(4.9, 0.0, -5.0), 0.1));
        assert!(!AHEAD.touches(Vec3::new(0.0, 4.9, -5.0), 0.1));
        assert!(!AHEAD.touches(Vec3::new(0.0, 0.0, 5.0), 1.0));
        assert!(AHEAD.touches(Vec3::new(0.0, 0.0, 0.5), 1.0));
    }

    #[test]
    fn a_view_puts_near_things_first_and_up_at_the_top() {
        let view = AHEAD.view(0.1);
        let clip = |p: Vec3| view.rows.map(|row| row.dot(p.extend(1.0)));
        let [x, y, z, w] = clip(Vec3::new(1.0, 1.0, -4.0));
        assert_eq!((x / w, y / w, w), (0.25, -0.5, 4.0));
        let [_, _, far, distance] = clip(Vec3::new(0.0, 0.0, -8.0));
        assert!(z / w > far / distance);
    }
}
