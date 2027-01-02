use thrust_core::math::Vec2;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Panini {
    pub strength: f32,
}

impl Panini {
    pub fn new(strength: f32) -> Option<Self> {
        (0.0..=1.0).contains(&strength).then_some(Self { strength })
    }

    pub fn ahead(self, across: f32) -> f32 {
        let strength = self.strength;
        let k = (across / (1.0 + strength)).powi(2);
        let root = (1.0 + k * (1.0 - strength * strength)).max(0.0).sqrt();
        let cosine = (root - k * strength) / (k + 1.0);
        cosine * (1.0 + strength) / (strength + cosine)
    }

    pub fn level(self, across: f32, ahead: f32) -> f32 {
        (self.strength * Vec2::new(across, ahead).length() + ahead) / (1.0 + self.strength)
    }

    pub fn vertical_fov(self, horizontal_fov: f32, size: [u32; 2]) -> f32 {
        let (sine, cosine) = (horizontal_fov * 0.5).sin_cos();
        let across = (1.0 + self.strength) * sine / (self.strength + cosine);
        2.0 * (across * size[1] as f32 / size[0] as f32).atan()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_leads_back_to_its_ray() {
        for strength in [0.0, 0.3, 1.0] {
            let panini = Panini { strength };
            for across in [-1.1, 0.0, 0.4, 1.3] {
                let ahead = panini.ahead(across);
                assert!((across / panini.level(across, ahead) - across).abs() < 1e-5);
            }
        }
        assert_eq!(Panini::new(1.1), None);
        assert_eq!(Panini::new(f32::NAN), None);
    }

    #[test]
    fn the_edge_lies_at_half_the_asked_angle() {
        let panini = Panini { strength: 1.0 };
        let fov = panini.vertical_fov(2.0, [1600, 900]);
        let across = (fov * 0.5).tan() * 16.0 / 9.0;
        assert!((across.atan2(panini.ahead(across)) - 1.0).abs() < 1e-5);
    }
}
