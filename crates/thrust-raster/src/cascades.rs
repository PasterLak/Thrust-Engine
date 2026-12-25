use crate::frame::{CASCADES, NEAR};
use crate::quality::Quality;
use thrust_core::math::{Mat4, Vec3, Vec4};
use thrust_scene::View;

const REACH: f32 = 300.0;
const SLACK: f32 = 1.08;
const CORNERS: [(f32, f32); 4] = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)];

#[derive(Clone, Copy)]
pub(crate) struct Volume {
    sides: [Vec4; 4],
    front: Vec4,
    reach: f32,
    pub smallest: f32,
    pub shadow: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct Eye {
    pub place: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub forward: Vec3,
    pub tan: [f32; 2],
    pub center: [f32; 2],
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

impl Cascade {
    pub fn holds(&self, eye: &Eye, near: f32, far: f32) -> bool {
        self.end == far
            && [near, far].into_iter().all(|depth| {
                let mut corners = CORNERS.into_iter().map(|(x, y)| eye.corner(x, y, depth));
                corners.all(|corner| self.volume.touches(corner, 0.0))
            })
    }
}

impl From<&thrust_core::Eye> for Eye {
    fn from(eye: &thrust_core::Eye) -> Self {
        Self {
            place: eye.pose.position,
            right: eye.pose.right(),
            up: eye.pose.up(),
            forward: eye.pose.forward(),
            tan: eye.fov.half(),
            center: eye.fov.center(),
        }
    }
}

impl Eye {
    pub fn on_monitor(view: &View, [width, height]: [u32; 2]) -> Self {
        let tan = (view.vertical_fov * 0.5).tan();
        let forward = view.forward.normalize();
        let right = forward.cross(Vec3::Y).normalize_or(Vec3::X);
        Self {
            place: view.eye,
            right,
            up: right.cross(forward),
            forward,
            tan: [tan * width as f32 / height as f32, tan],
            center: [0.0; 2],
        }
    }

    pub fn around(eyes: &[Self]) -> Self {
        let sum = |part: fn(&Self) -> Vec3| eyes.iter().map(part).sum::<Vec3>();
        let forward = sum(|eye| eye.forward).normalize();
        let right = sum(|eye| eye.right).reject_from(forward).normalize();
        let up = right.cross(forward);
        let middle = sum(|eye| eye.place) / eyes.len() as f32;
        let mut tan = [0.0f32; 2];
        for eye in eyes {
            for (x, y) in CORNERS {
                let ray = eye.corner(x, y, 1.0) - eye.place;
                let ahead = ray.dot(forward);
                tan[0] = tan[0].max(ray.dot(right).abs() / ahead);
                tan[1] = tan[1].max(ray.dot(up).abs() / ahead);
            }
        }
        let back = eyes.iter().map(|eye| {
            let aside = eye.place - middle;
            let needed = (aside.dot(right).abs() / tan[0]).max(aside.dot(up).abs() / tan[1]);
            needed - aside.dot(forward)
        });
        Self {
            place: middle - forward * back.fold(0.0, f32::max),
            right,
            up,
            forward,
            tan,
            center: [0.0; 2],
        }
    }

    pub fn face(place: Vec3, face: usize, tan: f32) -> Self {
        let (right, up, forward) = match face {
            0 => (Vec3::NEG_Z, Vec3::NEG_Y, Vec3::X),
            1 => (Vec3::Z, Vec3::NEG_Y, Vec3::NEG_X),
            2 => (Vec3::X, Vec3::Z, Vec3::Y),
            3 => (Vec3::X, Vec3::NEG_Z, Vec3::NEG_Y),
            4 => (Vec3::X, Vec3::NEG_Y, Vec3::Z),
            _ => (Vec3::NEG_X, Vec3::NEG_Y, Vec3::NEG_Z),
        };
        Self {
            place,
            right,
            up,
            forward,
            tan: [tan; 2],
            center: [0.0; 2],
        }
    }

    pub fn mirrored(&self, plane: Vec4) -> Self {
        let normal = plane.truncate();
        let turn = |axis: Vec3| axis - normal * (2.0 * axis.dot(normal));
        Self {
            place: self.place - normal * (2.0 * plane.dot(self.place.extend(1.0))),
            right: turn(self.right),
            up: turn(self.up),
            forward: turn(self.forward),
            ..*self
        }
    }

    pub fn matrix_before(&self, plane: Vec4, near: f32, far: f32) -> Mat4 {
        let matrix = self.matrix(near, far);
        let back = matrix.inverse();
        let shown = back.transpose() * plane;
        let corner = back * Vec4::new(shown.x.signum(), shown.y.signum(), 1.0, 1.0);
        let mut rows = matrix.transpose();
        rows.z_axis = plane * (2.0 * rows.w_axis.dot(corner) / plane.dot(corner)) - rows.w_axis;
        rows.transpose()
    }

    pub fn axis(&self) -> Vec3 {
        self.forward + self.right * self.center[0] + self.up * self.center[1]
    }

    pub fn volume(&self) -> Volume {
        let plane = |normal: Vec3| normal.extend(-normal.dot(self.place));
        let side = |axis: Vec3, tan: f32| (self.forward * tan + axis).normalize();
        let ([x, y], [aside, above]) = (self.tan, self.center);
        Volume::new(
            [
                plane(self.forward),
                plane(side(self.right, x - aside)),
                plane(side(-self.right, x + aside)),
                plane(side(self.up, y - above)),
                plane(side(-self.up, y + above)),
            ],
            0.0,
            false,
        )
    }

    fn corner(&self, x: f32, y: f32, depth: f32) -> Vec3 {
        self.place + (self.axis() + self.right * (x * self.tan[0]) + self.up * (y * self.tan[1])) * depth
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
            Vec4::new(
                self.center[0] / self.tan[0],
                self.center[1] / self.tan[1],
                (far + near) / depth,
                -1.0,
            ),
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

    pub fn shift(&mut self, way: Vec3) {
        for cascade in self.kept.iter_mut().flatten() {
            cascade.matrix *= Mat4::from_translation(way);
            cascade.volume.shift(way);
        }
    }

    pub fn cascades(&self) -> &[Option<Cascade>; CASCADES] {
        &self.kept
    }

    pub fn update(&mut self, eye: &Eye, light: Vec3, quality: &Quality, anchor: Vec3) -> [bool; CASCADES] {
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
            self.kept[index] = Some(cascade(
                eye,
                light,
                quality.shadow_side,
                [near, far],
                slack,
                anchor,
            ));
            true
        })
    }
}

pub(crate) fn cascade(
    eye: &Eye,
    light: Vec3,
    side: u32,
    [near, far]: [f32; 2],
    slack: f32,
    anchor: Vec3,
) -> Cascade {
    let slant = (eye.tan[0] * eye.tan[0] + eye.tan[1] * eye.tan[1]).max(1e-4);
    let middle = ((near + far) * 0.5 * (1.0 + slant)).min(far);
    let radius = ((far - middle).powi(2) + far * far * slant).sqrt().max(0.1) * slack;
    let texel = radius * 2.0 / side as f32;
    let across = if light.y.abs() > 0.99 { Vec3::X } else { Vec3::Y }
        .cross(light)
        .normalize();
    let upward = light.cross(across);
    let center = eye.place + eye.forward * middle;
    let snap = |axis: Vec3| {
        let (axis, texel) = (axis.as_dvec3(), f64::from(texel));
        let start = anchor.as_dvec3().dot(axis);
        (((center.as_dvec3().dot(axis) + start) / texel).round() * texel - start) as f32
    };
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
            center: [0.0; 2],
        }
    }

    fn pair() -> [Eye; 2] {
        let head = thrust_core::Pose::looking(Vec3::new(1.0, 1.7, 0.5), Vec3::new(4.0, 0.5, -3.0));
        let left = thrust_core::Fov {
            left: -1.3,
            right: 0.8,
            up: 0.9,
            down: -1.2,
        };
        thrust_core::Eye::pair(head, 0.064, left)
            .each_ref()
            .map(Eye::from)
    }

    #[test]
    fn one_view_holds_what_both_eyes_see() {
        let eyes = pair();
        let both = Eye::around(&eyes).volume();
        for eye in &eyes {
            for (x, y) in CORNERS {
                for depth in [0.1, 1.0, 500.0] {
                    assert!(both.touches(eye.corner(x, y, depth), 0.001));
                }
            }
        }
        let alone = Eye::around(&eyes[..1]);
        assert!(alone.place.distance(eyes[0].place) < 1e-6);
    }

    #[test]
    fn the_volume_agrees_with_the_matrix() {
        agrees(eye());
        pair().into_iter().for_each(agrees);
    }

    fn agrees(eye: Eye) {
        let (near, far) = (0.1, 100.0);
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
    fn a_mirrored_eye_sees_the_mirror_where_the_eye_sees_it() {
        let plane = Vec3::new(0.2, 0.1, 1.0).normalize().extend(4.0);
        for eye in pair().into_iter().chain([eye()]) {
            let other = eye.mirrored(plane);
            let (straight, turned) = (eye.matrix(0.1, 100.0), other.matrix_before(plane, 0.1, 100.0));
            let at = |matrix: Mat4, point: Vec3| {
                let clip = matrix * point.extend(1.0);
                clip.truncate() / clip.w
            };
            for step in 0..20 {
                let away = Vec3::new(step as f32 * 0.3 - 3.0, (step % 7) as f32 * 0.4 - 1.0, 0.0);
                let height = plane.dot(away.extend(1.0));
                let on = away - plane.truncate() * height;
                let (seen, mirrored) = (at(straight, on), at(turned, on));
                assert!((seen.x - mirrored.x).abs() < 1e-3 && (seen.y - mirrored.y).abs() < 1e-3);
                let clip = turned * on.extend(1.0);
                assert!((clip.z + clip.w).abs() < 1e-2, "{clip}");
                let before = turned * (on + plane.truncate() * 0.5).extend(1.0);
                assert!(before.z > -before.w, "{before}");
            }
        }
    }

    #[test]
    fn far_cascades_rest_until_the_view_leaves_them() {
        let light = Vec3::new(0.4, 0.7, 0.3).normalize();
        let quality = Quality::desktop();
        let mut shadows = Shadows::new();
        let mut eye = eye();
        assert_eq!(
            shadows.update(&eye, light, &quality, Vec3::ZERO),
            [true, true, true, false]
        );
        let mut drawn = [0; CASCADES];
        for _ in 0..8 {
            let fresh = shadows.update(&eye, light, &quality, Vec3::ZERO);
            assert!(!(fresh[1] && fresh[2]));
            for (count, fresh) in drawn.iter_mut().zip(fresh) {
                *count += u32::from(fresh);
            }
        }
        assert_eq!(drawn, [8, 4, 2, 0]);
        eye.place += Vec3::X * 100.0;
        assert_eq!(
            shadows.update(&eye, light, &quality, Vec3::ZERO),
            [true, true, true, false]
        );
        shadows.forget();
        assert!(shadows.cascades().iter().all(Option::is_none));
        let fresh = Quality {
            fresh_shadows: true,
            ..quality
        };
        for _ in 0..4 {
            assert_eq!(
                shadows.update(&eye, light, &fresh, Vec3::ZERO),
                [true, true, true, false]
            );
        }
    }

    #[test]
    fn a_cascade_holds_its_slice_of_the_view() {
        let eye = eye();
        let light = Vec3::new(0.4, 0.7, 0.3).normalize();
        let cascade = cascade(&eye, light, 1024, [5.0, 20.0], 1.0, Vec3::ZERO);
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
