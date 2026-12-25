use super::{RigidBodies, vector};
use rapier3d::prelude::Collider;
use thrust_core::math::Vec3;

const STEP: f32 = 0.008;
const STEPS: usize = 32;
const ROUNDS: usize = 6;
const NEAR: usize = 16;
const PROGRESS: f32 = 2e-4;

pub type Spot = (Vec3, f32);

fn depth(collider: &Collider, place: Vec3, radius: f32) -> Option<Vec3> {
    let found = collider
        .shape()
        .project_point(collider.position(), vector(place), false);
    let surface = Vec3::from_array(found.point.to_array());
    let away = place - surface;
    let distance = away.length();
    if !found.is_inside && distance >= radius {
        return None;
    }
    let normal = if distance > 1e-6 { away / distance } else { Vec3::Y };
    Some(if found.is_inside {
        -normal * (distance + radius)
    } else {
        normal * (radius - distance)
    })
}

fn deepest<'a>(colliders: impl Iterator<Item = &'a Collider>, middle: Vec3, spots: &[Spot]) -> Option<Vec3> {
    let found = colliders.flat_map(|collider| {
        spots
            .iter()
            .filter_map(move |(offset, radius)| depth(collider, middle + *offset, *radius))
    });
    found.max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
}

impl RigidBodies {
    pub fn way(&self, from: Vec3, to: Vec3, spots: &[Spot]) -> Vec3 {
        let reach = |spot: &Spot| spot.0.length() + spot.1;
        let reach = spots.iter().map(reach).fold(0.0, f32::max) + STEP;
        let (low, high) = (from.min(to) - reach, from.max(to) + reach);
        let mut near: [Option<&Collider>; NEAR] = [None; NEAR];
        let mut count = 0;
        for (_, collider) in self.world.colliders.iter() {
            if collider.parent().is_some() || !collider.is_enabled() || count == NEAR {
                continue;
            }
            let bounds = collider.compute_aabb();
            let least = Vec3::from_array(bounds.mins.to_array());
            let most = Vec3::from_array(bounds.maxs.to_array());
            if low.cmple(most).all() && high.cmpge(least).all() {
                near[count] = Some(collider);
                count += 1;
            }
        }
        if count == 0 {
            return to;
        }
        let walls = || near[..count].iter().flatten().copied();
        let mut place = from;
        let mut wall = Vec3::ZERO;
        for _ in 0..STEPS {
            let before = place;
            let left = to - place;
            let along = left - wall * left.dot(wall).min(0.0);
            place += along.clamp_length_max(STEP);
            wall = Vec3::ZERO;
            for _ in 0..ROUNDS {
                let Some(out) = deepest(walls(), place, spots) else {
                    break;
                };
                place += out;
                wall = out.normalize_or_zero();
            }
            if place.distance(before) < PROGRESS || place == to {
                break;
            }
        }
        place
    }

    pub fn squeeze(&self, middle: Vec3, spots: &[Spot]) -> Vec3 {
        let bodies = self.bodies.iter().filter(|body| {
            let near = |spot: &Spot| {
                body.now.1.distance_squared(middle + spot.0) < (body.reach + spot.1) * (body.reach + spot.1)
            };
            spots.iter().any(near)
        });
        let state = |body: &super::Body| self.world.bodies.get(body.handle);
        let colliders = bodies
            .filter_map(state)
            .flat_map(|state| state.colliders())
            .filter_map(|handle| self.world.colliders.get(*handle));
        deepest(colliders, middle, spots).unwrap_or(Vec3::ZERO)
    }

    pub fn lag(&self, body: usize) -> Vec3 {
        let body = &self.bodies[body];
        body.held
            .as_ref()
            .map_or(Vec3::ZERO, |held| body.now.1 - held.start())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_core::math::vec3;

    const FIST: [Spot; 2] = [(Vec3::ZERO, 0.03), (vec3(0.0, 0.0, -0.08), 0.01)];

    fn room() -> RigidBodies {
        let mut bodies = RigidBodies::new(0.2, 1.7);
        bodies.add_wall(vec3(0.0, 0.7, 0.0), vec3(0.5, 0.02, 0.5), 0.0);
        bodies.add_wall(vec3(0.0, 1.0, -0.6), vec3(2.0, 1.0, 0.1), 0.0);
        bodies
    }

    #[test]
    fn a_hand_stops_on_a_table_and_slides_along_it() {
        let bodies = room();
        let mut place = vec3(0.0, 1.0, 0.2);
        for _ in 0..20 {
            place = bodies.way(place, vec3(0.1, 0.4, 0.2), &FIST);
        }
        assert!((place - vec3(0.1, 0.75, 0.2)).length() < 0.002, "{place}");
        for _ in 0..20 {
            place = bodies.way(place, vec3(0.3, 0.4, 0.3), &FIST);
        }
        assert!((place - vec3(0.3, 0.75, 0.3)).length() < 0.002, "{place}");
    }

    #[test]
    fn a_fast_hand_does_not_jump_through_a_table() {
        let bodies = room();
        let place = bodies.way(vec3(0.0, 0.8, 0.2), vec3(0.0, 0.62, 0.2), &FIST);
        assert!(place.y > 0.745, "{place}");
    }

    #[test]
    fn the_fingers_stop_before_the_palm_does() {
        let bodies = room();
        let place = bodies.way(vec3(0.0, 1.3, -0.3), vec3(0.0, 1.3, -0.6), &FIST);
        assert!((place.z + 0.41).abs() < 0.002, "{place}");
        let free = vec3(0.4, 1.4, 0.3);
        assert_eq!(bodies.way(vec3(0.0, 1.3, 0.3), free, &FIST), free);
    }
}
