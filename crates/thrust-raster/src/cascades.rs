use crate::frame::{CASCADES, NEAR};
use crate::quality::Quality;
use thrust_core::math::{Mat4, Vec3, Vec4};

const REACH: f32 = 300.0;
const SLACK: f32 = 1.08;

#[derive(Clone, Copy)]
pub(crate) struct Volume {
    sides: [Vec4; 4],
    front: Vec4,
    pub smallest: f32,
    pub shadow: bool,
}

pub(crate) struct Eye {
    pub place: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub forward: Vec3,
    pub tan: [f32; 2],
}

#[derive(Clone, Copy)]
pub(crate) struct Cascade {
    pub matrix: Mat4,
    pub end: f32,
    pub texel: f32,
    pub volume: Volume,
}

impl Volume {
    fn new([front, a, b, c, d]: [Vec4; 5], smallest: f32, shadow: bool) -> Self {
        let sides = Mat4::from_cols(a, b, c, d).transpose();
        Self {
            sides: [sides.x_axis, sides.y_axis, sides.z_axis, sides.w_axis],
            front,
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
        sides.cmpgt(Vec4::splat(-radius)).all() & (ahead > -radius)
    }
}

impl Cascade {
    pub fn holds(&self, eye: &Eye, near: f32, far: f32) -> bool {
        let sides = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)];
        self.end == far
            && [near, far].into_iter().all(|depth| {
                let mut corners = sides.into_iter().map(|(x, y)| eye.corner(x, y, depth));
                corners.all(|corner| self.volume.touches(corner, 0.0))
            })
    }
}

impl Eye {
    pub fn volume(&self) -> Volume {
        let plane = |normal: Vec3| normal.extend(-normal.dot(self.place));
        let side = |axis: Vec3, tan: f32| (self.forward * tan + axis).normalize();
        let [x, y] = self.tan;
        Volume::new(
            [
                plane(self.forward),
                plane(side(self.right, x)),
                plane(side(-self.right, x)),
                plane(side(self.up, y)),
                plane(side(-self.up, y)),
            ],
            0.0,
            false,
        )
    }

    fn corner(&self, x: f32, y: f32, depth: f32) -> Vec3 {
        self.place + (self.forward + self.right * (x * self.tan[0]) + self.up * (y * self.tan[1])) * depth
    }

    pub fn matrix(&self, near: f32, far: f32) -> Mat4 {
        let view = Mat4::from_cols(
            Vec4::new(self.right.x, self.up.x, -self.forward.x, 0.0),
            Vec4::new(self.right.y, self.up.y, -self.forward.y, 0.0),
            Vec4::new(self.right.z, self.up.z, -self.forward.z, 0.0),
            Vec4::new(
                -self.right.dot(self.place),
                -self.up.dot(self.place),
                self.forward.dot(self.place),
                1.0,
            ),
        );
        let depth = near - far;
        let lens = Mat4::from_cols(
            Vec4::X / self.tan[0],
            Vec4::Y / self.tan[1],
            Vec4::new(0.0, 0.0, (far + near) / depth, -1.0),
            Vec4::new(0.0, 0.0, 2.0 * far * near / depth, 0.0),
        );
        lens * view
    }
}

pub(crate) fn split(index: usize, count: usize, near: f32, distance: f32) -> f32 {
    let part = index as f32 / count as f32;
    let even = near + (distance - near) * part;
    let grown = near * (distance / near).powf(part);
    even * 0.25 + grown * 0.75
}

pub(crate) struct Shadows {
    kept: [Option<Cascade>; CASCADES],
    turn: usize,
}

impl Shadows {
    pub fn new() -> Self {
        Self {
            kept: [None; CASCADES],
            turn: 0,
        }
    }

    pub fn forget(&mut self) {
        self.kept = [None; CASCADES];
    }

    pub fn cascades(&self) -> &[Option<Cascade>; CASCADES] {
        &self.kept
    }

    pub fn update(&mut self, eye: &Eye, light: Vec3, quality: &Quality) -> [bool; CASCADES] {
        self.turn += 1;
        let count = quality.shadow_cascades as usize;
        std::array::from_fn(|index| {
            if index >= count {
                return false;
            }
            let edge = |index| split(index, count, 0.5, quality.shadow_distance);
            let near = if index == 0 { NEAR } else { edge(index) };
            let far = edge(index + 1);
            let rests = index > 0 && !quality.fresh_shadows;
            let due = !rests || self.turn % (2 << (index - 1)) == 1 << (index - 1);
            if !due && self.kept[index].is_some_and(|kept| kept.holds(eye, near, far)) {
                return false;
            }
            let slack = if rests { SLACK } else { 1.0 };
            self.kept[index] = Some(cascade(eye, light, quality.shadow_side, [near, far], slack));
            true
        })
    }
}

pub(crate) fn cascade(eye: &Eye, light: Vec3, side: u32, [near, far]: [f32; 2], slack: f32) -> Cascade {
    let slant = (eye.tan[0] * eye.tan[0] + eye.tan[1] * eye.tan[1]).max(1e-4);
    let middle = ((near + far) * 0.5 * (1.0 + slant)).min(far);
    let radius = ((far - middle).powi(2) + far * far * slant).sqrt().max(0.1) * slack;
    let texel = radius * 2.0 / side as f32;
    let across = if light.y.abs() > 0.99 { Vec3::X } else { Vec3::Y }
        .cross(light)
        .normalize();
    let upward = light.cross(across);
    let center = eye.place + eye.forward * middle;
    let snap = |axis: Vec3| (center.dot(axis) / texel).round() * texel;
    let (x, y, z) = (snap(across), snap(upward), center.dot(light));
    let (front, back) = (z + radius + REACH, z - radius);
    let deep = -2.0 / (front - back);
    let row = |axis: Vec3, scale: f32, shift: f32| (axis * scale).extend(shift);
    let rows = [
        row(across, 1.0 / radius, -x / radius),
        row(upward, 1.0 / radius, -y / radius),
        row(light, deep, (front + back) / (front - back)),
        Vec4::W,
    ];
    let matrix = Mat4::from_cols(rows[0], rows[1], rows[2], rows[3]).transpose();
    Cascade {
        matrix,
        end: far,
        texel,
        volume: Volume::new(
            [
                light.extend(-back),
                across.extend(radius - x),
                (-across).extend(radius + x),
                upward.extend(radius - y),
                (-upward).extend(radius + y),
            ],
            texel * 0.75,
            true,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eye() -> Eye {
        Eye {
            place: Vec3::new(3.0, 2.0, 1.0),
            right: Vec3::X,
            up: Vec3::Y,
            forward: Vec3::NEG_Z,
            tan: [0.9, 0.5],
        }
    }

    #[test]
    fn the_volume_agrees_with_the_matrix() {
        let (eye, near, far) = (eye(), 0.1, 100.0);
        let (matrix, volume) = (eye.matrix(near, far), eye.volume());
        for step in 0..1000 {
            let part = |stride: i32| (step * stride % 97) as f32 / 97.0 - 0.5;
            let point = eye.place + Vec3::new(part(31) * 60.0, part(17) * 40.0, part(53) * 60.0);
            let clip = matrix * point.extend(1.0);
            let inside = clip.w > 0.0 && clip.x.abs() < clip.w && clip.y.abs() < clip.w;
            assert_eq!(inside, volume.touches(point, 0.0), "{point}");
        }
    }

    #[test]
    fn far_cascades_rest_until_the_view_leaves_them() {
        let light = Vec3::new(0.4, 0.7, 0.3).normalize();
        let quality = Quality::desktop();
        let mut shadows = Shadows::new();
        let mut eye = eye();
        assert_eq!(shadows.update(&eye, light, &quality), [true, true, true, false]);
        let mut drawn = [0; CASCADES];
        for _ in 0..8 {
            let fresh = shadows.update(&eye, light, &quality);
            assert!(!(fresh[1] && fresh[2]));
            for (count, fresh) in drawn.iter_mut().zip(fresh) {
                *count += u32::from(fresh);
            }
        }
        assert_eq!(drawn, [8, 4, 2, 0]);
        eye.place += Vec3::X * 100.0;
        assert_eq!(shadows.update(&eye, light, &quality), [true, true, true, false]);
        shadows.forget();
        assert!(shadows.cascades().iter().all(Option::is_none));
        let fresh = Quality {
            fresh_shadows: true,
            ..quality
        };
        for _ in 0..4 {
            assert_eq!(shadows.update(&eye, light, &fresh), [true, true, true, false]);
        }
    }

    #[test]
    fn a_cascade_holds_its_slice_of_the_view() {
        let eye = eye();
        let light = Vec3::new(0.4, 0.7, 0.3).normalize();
        let cascade = cascade(&eye, light, 1024, [5.0, 20.0], 1.0);
        for depth in [5.0, 12.0, 20.0] {
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let point = eye.place
                    + (eye.forward + eye.right * (x * eye.tan[0]) + eye.up * (y * eye.tan[1])) * depth;
                let clip = cascade.matrix * point.extend(1.0);
                assert!(clip.truncate().abs().max_element() < 1.01, "{clip}");
                assert!(cascade.volume.touches(point, 0.1));
            }
        }
    }
}
