use super::Renderer;
use crate::backend::Backend;
use crate::cascades::Eye;
use thrust_core::math::{Vec2, Vec3, vec2};
use thrust_core::{Error, Result};
use thrust_scene::{Panini, View};

const LEAST_AHEAD: f32 = 0.25;

fn bent(mut eye: Eye, strength: f32) -> Result<(Eye, [f32; 4])> {
    if strength <= 0.0 {
        return Ok((eye, [0.0; 4]));
    }
    let [across, down] = eye.tan;
    let ahead = Panini { strength }.ahead(across);
    if ahead.is_nan() || ahead < LEAST_AHEAD {
        return Err(Error::new(
            "raster.panini",
            "the picture is wider than this renderer can bend, about 160 degrees",
        ));
    }
    eye.tan = [across / ahead, down / ahead];
    Ok((eye, [strength, across, down, 0.0]))
}

fn place(eye: &Eye, strength: f32, position: Vec3) -> Option<Vec2> {
    let away = position - eye.place;
    let [x, y, z] = [eye.right, eye.up, eye.forward].map(|axis| away.dot(axis));
    if z <= 0.0 {
        return None;
    }
    let spot = vec2(x, y) / (Panini { strength }.level(x, z) * Vec2::from_array(eye.tan));
    (spot.abs().max_element() <= 1.0).then(|| spot * vec2(0.5, -0.5) + 0.5)
}

fn ray(eye: &Eye, strength: f32, place: Vec2) -> Vec3 {
    let spot = (place * 2.0 - 1.0) * vec2(eye.tan[0], -eye.tan[1]);
    let ahead = Panini { strength }.ahead(spot.x);
    (eye.right * spot.x + eye.up * spot.y + eye.forward * ahead).normalize()
}

impl<B: Backend> Renderer<B> {
    fn seen(&self, view: &View) -> Eye {
        Eye::on_monitor(view, self.roll, self.device.output())
    }

    pub(super) fn bent_eye(&self, view: &View) -> Result<(Eye, [f32; 4])> {
        bent(self.seen(view), self.effects.panini)
    }

    pub fn place(&self, view: &View, position: Vec3) -> Option<Vec2> {
        place(&self.seen(view), self.effects.panini, position)
    }

    pub fn ray(&self, view: &View, at: Vec2) -> Vec3 {
        ray(&self.seen(view), self.effects.panini, at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_core::math::vec3;

    fn eye(vertical_fov: f32) -> Eye {
        let view = View {
            eye: vec3(1.0, 2.0, 3.0),
            forward: vec3(0.2, -0.1, -1.0),
            vertical_fov,
            time: 0.0,
            delta: 0.0,
            reset: false,
            debug: 0,
        };
        Eye::on_monitor(&view, 0.1, [1280, 720])
    }

    #[test]
    fn a_ray_leads_back_to_its_place() {
        let eye = eye(1.1);
        for strength in [0.0, 0.5, 1.0] {
            for spot in [vec2(0.5, 0.5), vec2(0.03, 0.1), vec2(0.95, 0.8)] {
                let found = place(&eye, strength, eye.place + ray(&eye, strength, spot) * 9.0);
                assert!(found.unwrap().distance(spot) < 1e-4);
            }
        }
        assert_eq!(place(&eye, 1.0, eye.place - eye.forward), None);
    }

    #[test]
    fn the_flat_picture_holds_every_ray_of_the_bent_one() {
        let eye = eye(1.1);
        let (flat, _) = bent(eye, 1.0).unwrap();
        for step in 0..=40 {
            let along = step as f32 / 40.0;
            for spot in [
                vec2(along, 0.0),
                vec2(along, 1.0),
                vec2(0.0, along),
                vec2(1.0, along),
            ] {
                let ray = ray(&eye, 1.0, spot);
                let ahead = ray.dot(eye.forward) * 1.0001;
                assert!(ray.dot(eye.right).abs() <= ahead * flat.tan[0]);
                assert!(ray.dot(eye.up).abs() <= ahead * flat.tan[1]);
            }
        }
    }

    #[test]
    fn nothing_changes_without_strength_and_half_a_turn_is_refused() {
        let plain = eye(1.1);
        assert_eq!(bent(plain, 0.0).unwrap().0.tan, plain.tan);
        assert!(bent(eye(1.8), 1.0).is_err());
    }
}
