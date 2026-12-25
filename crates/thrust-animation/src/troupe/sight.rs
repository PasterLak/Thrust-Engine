use thrust_core::math::Vec3;

#[derive(Clone, Copy, Debug)]
pub struct Sight {
    pub eye: Vec3,
    forward: Vec3,
    edge: [f32; 2],
}

impl Sight {
    pub fn new(eye: Vec3, forward: Vec3, vertical_fov: f32, aspect: f32) -> Self {
        let up = (vertical_fov * 0.5).tan();
        let corner = (up * aspect).hypot(up);
        let long = corner.hypot(1.0);
        Self {
            eye,
            forward: forward.normalize_or(Vec3::NEG_Z),
            edge: [1.0 / long, corner / long],
        }
    }

    pub fn sees(&self, center: Vec3, radius: f32) -> bool {
        let way = center - self.eye;
        let along = way.dot(self.forward);
        let aside = (way.length_squared() - along * along).max(0.0).sqrt();
        let [cosine, sine] = self.edge;
        aside * cosine - along * sine <= radius && along >= -radius
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sphere_is_seen_in_front_and_at_the_edge() {
        let sight = Sight::new(Vec3::Y, Vec3::Z, 1.0, 1.5);
        assert!(sight.sees(Vec3::new(0.0, 1.0, 50.0), 1.0));
        assert!(sight.sees(Vec3::new(0.0, 1.0, -0.5), 1.0));
        assert!(!sight.sees(Vec3::new(0.0, 1.0, -5.0), 1.0));
        let half = (0.5f32.tan() * 1.5).hypot(0.5f32.tan());
        let edge = Vec3::new(half * 20.0, 1.0, 20.0);
        assert!(sight.sees(edge + Vec3::X * 0.9, 1.0));
        assert!(!sight.sees(edge + Vec3::X * 2.0, 1.0));
    }
}
