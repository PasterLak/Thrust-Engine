#[cfg(all(feature = "dlss", windows))]
use crate::frame::FrameData;
use thrust_core::math::{Mat4, Vec3, Vec4};

#[cfg(all(feature = "dlss", windows))]
const NEAR_PLANE: f32 = 0.05;

pub(crate) fn projection(eye: Vec3, right: Vec3, up: Vec3, forward: Vec3) -> Mat4 {
    let row = |axis: Vec3| axis.extend(-axis.dot(eye));
    Mat4::from_cols(row(right), row(up), Vec4::W, row(forward)).transpose()
}

pub(crate) fn parallel_projection(eye: Vec3, right: Vec3, up: Vec3) -> Mat4 {
    let row = |axis: Vec3| axis.extend(-axis.dot(eye));
    Mat4::from_cols(row(right), row(up), Vec4::W, Vec4::W).transpose()
}

pub fn halton(mut index: u32, base: u32) -> f32 {
    let mut result = 0.0;
    let mut fraction = 1.0;
    while index > 0 {
        fraction /= base as f32;
        result += fraction * (index % base) as f32;
        index /= base;
    }
    result
}

#[cfg(all(feature = "dlss", windows))]
pub(super) fn view_matrices(data: &FrameData) -> [Mat4; 2] {
    let axes = [data.right, data.up, data.forward];
    let shift = axes.map(|axis| -axis.dot(data.eye));
    let turn = Mat4::from_cols(
        axes[0].extend(shift[0]),
        axes[1].extend(shift[1]),
        axes[2].extend(shift[2]),
        Vec4::W,
    )
    .transpose();
    let clip = Mat4::from_cols(
        Vec4::X / data.tan_x,
        Vec4::Y / data.tan_y,
        Vec4::W,
        Vec4::Z * NEAR_PLANE,
    );
    [turn, clip]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_centers_points_ahead_and_scales_by_distance() {
        let matrix = projection(Vec3::new(1.0, 2.0, 3.0), Vec3::X, Vec3::Y, Vec3::NEG_Z);
        let clip = matrix * Vec4::new(2.0, 2.0, -7.0, 1.0);
        assert_eq!((clip.x / clip.w, clip.y / clip.w, clip.w), (0.1, 0.0, 10.0));
    }

    #[test]
    fn a_parallel_projection_ignores_the_distance() {
        let matrix = parallel_projection(Vec3::Y, Vec3::X * 0.5, Vec3::Y * 0.25);
        let clip = |z| matrix * Vec4::new(1.0, 3.0, z, 1.0);
        assert_eq!(clip(-2.0), clip(-90.0));
        assert_eq!((clip(0.0).x, clip(0.0).y, clip(0.0).w), (0.5, 0.5, 1.0));
    }

    #[test]
    fn halton_matches_known_values() {
        assert_eq!([halton(1, 2), halton(2, 2), halton(3, 2)], [0.5, 0.25, 0.75]);
        assert!((halton(2, 3) - 2.0 / 3.0).abs() < 1e-6);
    }
}
