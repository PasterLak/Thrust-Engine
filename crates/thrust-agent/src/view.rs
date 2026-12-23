use crate::arguments::{Arguments, bad};
use crate::listing::{Listing, rounded};
use crate::project::{Bounds, Camera, Project};
use crate::query::names_of;
use crate::session::Session;
use serde_json::{Map, Value, json};
use thrust_core::math::Vec3;
use thrust_core::{Error, Result};

const DEFAULT_ROWS: u64 = 20;
const NEAREST: f32 = 0.01;
const WIDEST: f32 = 1.57;

pub(crate) struct Sight {
    pub rect: [f32; 4],
    pub distance: f32,
    pub coverage: f32,
}

pub(crate) fn sight(camera: &Camera, bounds: &Bounds) -> Option<Sight> {
    let forward = camera.forward.try_normalize()?;
    let side = if forward.y.abs() > 0.999 { Vec3::Z } else { Vec3::Y };
    let right = forward.cross(side).normalize();
    let up = right.cross(forward);
    let offset = bounds.center - camera.eye;
    let depth = offset.dot(forward);
    let radius = bounds.radius.max(0.0);
    if depth + radius <= NEAREST || !offset.is_finite() {
        return None;
    }
    let tangent = (camera.vertical_fov * 0.5).tan();
    let span = |along: f32, scale: f32| {
        let flat = along.hypot(depth);
        if flat <= radius {
            return [-1.0, 1.0];
        }
        let (angle, half) = (along.atan2(depth), (radius / flat).asin());
        [angle - half, angle + half].map(|edge| edge.clamp(-WIDEST, WIDEST).tan() / scale)
    };
    let [left, right_edge] = span(offset.dot(right), tangent * camera.aspect);
    let [bottom, top] = span(offset.dot(up), tangent);
    let place = |value: f32| (value * 0.5 + 0.5).clamp(0.0, 1.0);
    let rect = [
        place(left),
        1.0 - place(top),
        place(right_edge),
        1.0 - place(bottom),
    ];
    let (width, height) = (rect[2] - rect[0], rect[3] - rect[1]);
    let on_screen = left < 1.0 && right_edge > -1.0 && bottom < 1.0 && top > -1.0;
    on_screen.then_some(Sight {
        rect,
        distance: offset.length(),
        coverage: width * height,
    })
}

impl<P: Project> Session<P> {
    pub(crate) fn see(&mut self, project: &mut P, arguments: &Arguments<'_>) -> Result<Value> {
        match arguments.text("what")?.unwrap_or("view") {
            "view" => self.view(project, arguments),
            "picture" => self.picture(project, arguments),
            other => Err(bad(format_args!("unknown topic {other}, only view and picture"))),
        }
    }

    fn view(&mut self, project: &mut P, arguments: &Arguments<'_>) -> Result<Value> {
        let camera = project.camera().ok_or_else(|| {
            Error::new(
                "agent.no_camera",
                "this project has no camera, query with near instead",
            )
        })?;
        let scene = self.scene(project);
        let with = arguments
            .texts("with")?
            .iter()
            .map(|name| scene.setup.registry.find_component(name))
            .collect::<Result<Vec<_>>>()?;
        let mut seen = Vec::new();
        for entity in scene.world.entities() {
            if !with.iter().all(|component| (component.has)(scene.world, entity)) {
                continue;
            }
            let bounds = scene.setup.bounds_of(scene.world, entity);
            if let Some(sight) = bounds.and_then(|bounds| sight(&camera, &bounds)) {
                seen.push((entity, sight));
            }
        }
        seen.sort_unstable_by(|(first, a), (second, b)| {
            let order = b.coverage.total_cmp(&a.coverage);
            order.then(first.index().cmp(&second.index()))
        });
        let mut answer = Map::new();
        answer.insert("eye".into(), camera.eye.to_array().map(rounded).to_vec().into());
        answer.insert(
            "forward".into(),
            camera.forward.to_array().map(rounded).to_vec().into(),
        );
        answer.insert("visible".into(), seen.len().into());
        let limit = arguments.count("limit")?.unwrap_or(DEFAULT_ROWS) as usize;
        let mut rows = Listing::new(limit, arguments.count("bytes")?);
        for (entity, sight) in seen {
            if rows.is_full() {
                rows.skip();
                continue;
            }
            rows.push(json!({
                "id": format!("{entity:?}"),
                "has": names_of(&scene, entity),
                "rect": sight.rect.map(rounded),
                "distance": rounded(sight.distance),
                "coverage": rounded(sight.coverage),
            }));
        }
        rows.finish("rows", &mut answer);
        Ok(answer.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera() -> Camera {
        Camera {
            eye: Vec3::ZERO,
            forward: Vec3::X,
            vertical_fov: 90f32.to_radians(),
            aspect: 2.0,
        }
    }

    fn seen(center: [f32; 3], radius: f32) -> Option<Sight> {
        let center = Vec3::from_array(center);
        sight(&camera(), &Bounds { center, radius })
    }

    #[test]
    fn rectangles_match_the_projection() {
        let sight = seen([10.0, 0.0, 0.0], 1.0).unwrap();
        let half = 0.5 / 99f32.sqrt();
        let wanted = [0.5 - half / 2.0, 0.5 - half, 0.5 + half / 2.0, 0.5 + half];
        for (found, wanted) in sight.rect.iter().zip(wanted) {
            assert!((found - wanted).abs() < 1e-5);
        }
        assert_eq!(sight.distance, 10.0);
        let above_right = seen([10.0, 5.0, 10.0], 0.5).unwrap().rect;
        assert!(above_right[0] > 0.5 && above_right[3] < 0.5);
    }

    #[test]
    fn hidden_places_are_left_out() {
        assert!(seen([-10.0, 0.0, 0.0], 1.0).is_none());
        assert!(seen([0.0, 0.0, 50.0], 1.0).is_none());
        assert!(seen([10.0, 40.0, 0.0], 1.0).is_none());
        assert!(seen([f32::NAN, 0.0, 0.0], 1.0).is_none());
        assert_eq!(seen([0.2, 0.0, 0.0], 1.0).unwrap().coverage, 1.0);
    }
}
