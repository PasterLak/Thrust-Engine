use thrust_core::math::{Mat4, Vec3, Vec4};

pub fn projection(eye: Vec3, right: Vec3, up: Vec3, forward: Vec3) -> Mat4 {
    let row = |axis: Vec3| axis.extend(-axis.dot(eye));
    Mat4::from_cols(row(right), row(up), Vec4::W, row(forward)).transpose()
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
    fn halton_matches_known_values() {
        assert_eq!([halton(1, 2), halton(2, 2), halton(3, 2)], [0.5, 0.25, 0.75]);
        assert!((halton(2, 3) - 2.0 / 3.0).abs() < 1e-6);
    }
}
