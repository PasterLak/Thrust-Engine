use glam::{Mat3, Quat, Vec3};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub position: Vec3,
    pub rotation: Quat,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fov {
    pub left: f32,
    pub right: f32,
    pub up: f32,
    pub down: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eye {
    pub pose: Pose,
    pub fov: Fov,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct HostLayer {
    pub image: u32,
    pub layer: u32,
    pub size: [u32; 2],
}

impl Pose {
    pub const IDENTITY: Self = Self {
        position: Vec3::ZERO,
        rotation: Quat::IDENTITY,
    };

    pub fn looking(position: Vec3, target: Vec3) -> Self {
        let forward = (target - position).normalize();
        let right = forward.cross(Vec3::Y).normalize();
        Self {
            position,
            rotation: Quat::from_mat3(&Mat3::from_cols(right, right.cross(forward), -forward)),
        }
    }

    pub fn forward(&self) -> Vec3 {
        self.rotation * Vec3::NEG_Z
    }

    pub fn right(&self) -> Vec3 {
        self.rotation * Vec3::X
    }

    pub fn up(&self) -> Vec3 {
        self.rotation * Vec3::Y
    }
}

impl Fov {
    pub fn from_angles([left, right, up, down]: [f32; 4]) -> Self {
        Self {
            left: left.tan(),
            right: right.tan(),
            up: up.tan(),
            down: down.tan(),
        }
    }

    pub fn mirrored(&self) -> Self {
        Self {
            left: -self.right,
            right: -self.left,
            ..*self
        }
    }

    pub fn center(&self) -> [f32; 2] {
        [(self.left + self.right) * 0.5, (self.up + self.down) * 0.5]
    }

    pub fn half(&self) -> [f32; 2] {
        [(self.right - self.left) * 0.5, (self.up - self.down) * 0.5]
    }
}

impl Eye {
    pub fn pair(head: Pose, distance: f32, left: Fov) -> [Self; 2] {
        let aside = head.right() * (distance * 0.5);
        let eye = |position, fov| Self {
            pose: Pose { position, ..head },
            fov,
        };
        [
            eye(head.position - aside, left),
            eye(head.position + aside, left.mirrored()),
        ]
    }

    pub fn project(&self, point: Vec3) -> Option<[f32; 2]> {
        let offset = point - self.pose.position;
        let ahead = offset.dot(self.pose.forward());
        let ([x, y], [width, height]) = (self.fov.center(), self.fov.half());
        (ahead > 0.0).then(|| {
            [
                ((offset.dot(self.pose.right()) / ahead - x) / width + 1.0) * 0.5,
                (1.0 - (offset.dot(self.pose.up()) / ahead - y) / height) * 0.5,
            ]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: Fov = Fov {
        left: -1.2,
        right: 0.8,
        up: 0.9,
        down: -1.1,
    };

    #[test]
    fn the_sides_of_the_view_are_the_sides_of_the_picture() {
        let eye = Eye {
            pose: Pose::IDENTITY,
            fov: LEFT,
        };
        let corner = eye.project(Vec3::new(-2.4, 1.8, -2.0)).unwrap();
        let other = eye.project(Vec3::new(1.6, -2.2, -2.0)).unwrap();
        let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 1e-5;
        assert!(near(corner, [0.0, 0.0]) && near(other, [1.0, 1.0]));
        assert_eq!(eye.project(Vec3::Z), None);
    }

    #[test]
    fn a_pair_is_mirrored_and_apart_along_the_head() {
        let head = Pose::looking(Vec3::new(1.0, 2.0, 3.0), Vec3::new(5.0, 2.0, 3.0));
        let [left, right] = Eye::pair(head, 0.064, LEFT);
        assert!((right.pose.position - left.pose.position - Vec3::Z * 0.064).length() < 1e-5);
        assert_eq!((right.fov.left, right.fov.right), (-0.8, 1.2));
        assert!((head.forward() - Vec3::X).length() < 1e-5);
    }
}
