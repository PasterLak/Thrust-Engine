use super::eyes::Camera;
use super::{Lens, Pane, Renderer, View, unusable};
use crate::frame::FrameData;
use thrust_core::math::{Vec2, Vec3, Vec4, vec2};
use thrust_core::{Error, Result};

const LEAST_AHEAD: f32 = 0.01;

pub(crate) fn bend(strength: f32, tan_x: f32) -> Vec2 {
    vec2(strength / (1.0 + strength), tan_x)
}

pub(crate) fn bent(bend: Vec2, clip: Vec4) -> Vec4 {
    if bend.x <= 0.0 || clip.w <= 0.0 {
        return clip;
    }
    let level = vec2(clip.x * bend.y, clip.w).length();
    clip.truncate().extend(clip.w + (level - clip.w) * bend.x)
}

fn ahead(strength: f32, across: f32) -> f32 {
    let k = (across / (1.0 + strength)).powi(2);
    let root = (1.0 + k * (1.0 - strength * strength)).max(0.0).sqrt();
    let cosine = (root - k * strength) / (k + 1.0);
    cosine * (1.0 + strength) / (strength + cosine)
}

pub(super) fn fits(camera: &Camera) -> bool {
    (0.0..=1.0).contains(&camera.panini) && ahead(camera.panini, camera.half[0]) > LEAST_AHEAD
}

impl FrameData {
    pub(crate) fn widest(&self) -> [f32; 2] {
        let share = self.bend.x;
        let ahead = ahead(share / (1.0 - share), self.tan_x);
        [self.tan_x / ahead, self.tan_y / ahead]
    }
}

impl Lens {
    pub fn panini(horizontal_fov: f32, strength: f32, size: [u32; 2]) -> Self {
        let (sine, cosine) = (horizontal_fov * 0.5).sin_cos();
        let across = (1.0 + strength) * sine / (strength + cosine);
        Self::Panini {
            vertical_fov: 2.0 * (across * size[1] as f32 / size[0] as f32).atan(),
            strength,
        }
    }
}

impl Pane {
    pub fn place(&self, position: Vec3) -> Option<Vec2> {
        let camera = self.camera(0);
        let flat = camera.projection() * position.extend(1.0);
        let clip = bent(bend(camera.panini, camera.half[0]), flat);
        let inside = clip.w > 0.0 && clip.x.abs() <= clip.w && clip.y.abs() <= clip.w;
        inside.then(|| vec2(clip.x, -clip.y) / clip.w * 0.5 + 0.5)
    }

    pub fn ray(&self, place: Vec2) -> (Vec3, Vec3) {
        let camera = self.camera(0);
        let across = (place.x * 2.0 - 1.0) * camera.half[0];
        let down = (1.0 - place.y * 2.0) * camera.half[1];
        let aside = camera.right * across + camera.up * down;
        if camera.parallel {
            return (camera.eye + aside, camera.forward);
        }
        let ray = aside + camera.forward * ahead(camera.panini, across);
        (camera.eye, ray.normalize())
    }
}

impl Renderer {
    pub(super) fn monitor(&self, view: &View) -> Result<Camera> {
        let strength = self.settings.panini;
        let camera = Camera::on_monitor(view, self.roll, strength, self.output);
        if strength == 0.0 {
            return Ok(camera);
        }
        if !fits(&camera) {
            return Err(Error::new(
                "render.panini",
                "the strength lies between 0 and 1 and the picture spans less than 180 degrees",
            ));
        }
        let rayless = self.scene.as_ref().is_some_and(|scene| scene.rayless);
        let active = [
            (self.reconstructing(), "ray reconstruction"),
            (rayless, "a card without rays"),
        ];
        unusable(
            &active,
            "render.panini",
            "does not work with the Panini projection",
        )?;
        Ok(camera)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_core::math::vec3;

    fn pane(strength: f32) -> Pane {
        let size = [1600, 900];
        Pane {
            eye: vec3(3.0, 2.0, 1.0),
            forward: vec3(0.3, -0.2, -1.0),
            up: Vec3::Y,
            lens: Lens::panini(2.1, strength, size),
            size,
            corner: None,
        }
    }

    #[test]
    fn a_ray_leads_back_to_its_place() {
        for strength in [0.0, 0.4, 1.0] {
            let pane = pane(strength);
            for place in [vec2(0.5, 0.5), vec2(0.02, 0.1), vec2(0.97, 0.9), vec2(0.3, 0.99)] {
                let (eye, ray) = pane.ray(place);
                let found = pane.place(eye + ray * 7.0).unwrap();
                assert!(found.distance(place) < 1e-4, "{strength} {place} {found}");
            }
        }
    }

    #[test]
    fn the_edges_span_the_asked_angle() {
        for strength in [0.0, 0.5, 1.0] {
            let pane = pane(strength);
            let [left, right] = [0.0, 1.0].map(|x| pane.ray(vec2(x, 0.5)).1);
            assert!((left.angle_between(right) - 2.1).abs() < 1e-3);
        }
    }

    #[test]
    fn upright_lines_stay_upright_and_what_is_behind_is_unseen() {
        let level = Pane {
            forward: Vec3::NEG_Z,
            ..pane(1.0)
        };
        let places = [-1.0, 0.0, 1.5].map(|y| level.place(vec3(8.0, 2.0 + y, -2.0)).unwrap().x);
        assert!(places.iter().all(|x| (x - places[0]).abs() < 1e-5));
        assert_eq!(level.place(vec3(3.0, 2.0, 9.0)), None);
    }

    #[test]
    fn a_picture_of_half_a_turn_is_refused() {
        let mut pane = pane(1.0);
        assert!(pane.check([1600, 900]).is_ok());
        pane.lens = Lens::Panini {
            vertical_fov: 1.8,
            strength: 1.0,
        };
        assert!(pane.check([1600, 900]).is_err());
        pane.lens = Lens::Panini {
            vertical_fov: 0.9,
            strength: 1.5,
        };
        assert!(pane.check([1600, 900]).is_err());
    }
}
