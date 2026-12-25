use super::{RigidBodies, vector};
use crate::cloth::{Mover, Touch};
use rapier3d::prelude::{Collider, Ray, Vector};
use thrust_core::math::{Vec3, Vec4};

const THICKNESS: f32 = 0.013;
const REACH: f32 = 0.05;
const MOST: usize = 3;
const GAP: f32 = 0.4;
const BEYOND: f32 = 0.05;
const KEPT: f32 = 2.0;
const FASTEST_PUSH: f32 = 3.0;
const WAKES: f32 = 0.3;

fn plain(value: Vector) -> Vec3 {
    Vec3::from_array(value.to_array())
}

fn entry(collider: &Collider, from: Vec3, to: Vec3) -> Option<(Vec3, Vec3)> {
    let way = to - from;
    let length = way.length();
    if length < 1e-5 {
        return None;
    }
    let ray = Ray::new(vector(from), vector(way / length));
    let hit = collider
        .shape()
        .cast_ray_and_get_normal(collider.position(), &ray, length + BEYOND, true)?;
    let normal = plain(hit.normal);
    (hit.time_of_impact > 0.0 && normal != Vec3::ZERO)
        .then(|| (from + way * (hit.time_of_impact / length), normal))
}

impl RigidBodies {
    pub(crate) fn feel(
        &self,
        points: &[Vec3],
        outside: &mut Vec<Vec4>,
        [cell, delta]: [f32; 2],
        touches: &mut Vec<Touch>,
        movers: &mut Vec<Mover>,
    ) {
        touches.clear();
        movers.clear();
        outside.resize(points.len(), Vec4::ZERO);
        for place in outside.iter_mut() {
            place.w = f32::from(u8::from(place.w > 0.0));
        }
        let most = points.len() * MOST;
        touches.reserve(most);
        let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        for point in points {
            low = low.min(*point);
            high = high.max(*point);
        }
        for pusher in self.pushers.iter().filter(|pusher| pusher.present) {
            let padding = (cell * GAP - pusher.radius).max(0.0) + THICKNESS;
            let size = pusher.radius + padding;
            let near = size + REACH + pusher.step.length();
            if pusher.goal.clamp(low, high).distance(pusher.goal) > near {
                continue;
            }
            for (particle, point) in points.iter().enumerate() {
                let away = *point - (pusher.goal - pusher.step);
                if point.distance(pusher.goal) > near || touches.len() == most {
                    continue;
                }
                let normal = away.normalize_or(Vec3::Y);
                touches.push(Touch {
                    sample: particle,
                    mover: movers.len(),
                    place: pusher.goal + normal * size,
                    normal,
                    velocity: pusher.step / delta.max(1e-3),
                    push: Vec3::ZERO,
                });
            }
            movers.push(Mover::fixed());
        }
        for (_, collider) in self.world.colliders.iter() {
            let bounds = collider.compute_aabb();
            let reach = REACH + THICKNESS;
            let (least, most_far) = (plain(bounds.mins) - reach, plain(bounds.maxs) + reach);
            if !collider.is_enabled() || low.cmpgt(most_far).any() || high.cmplt(least).any() {
                continue;
            }
            let parent = collider.parent();
            let body = parent.and_then(|handle| self.bodies.iter().position(|body| body.handle == handle));
            if parent.is_some() && body.is_none() {
                continue;
            }
            let state = parent.and_then(|handle| self.world.bodies.get(handle));
            let loose = body.is_some_and(|body| self.bodies[body].held.is_none());
            let free = state.filter(|state| loose && !state.is_sleeping());
            let mover = movers.len();
            movers.push(Mover {
                body,
                inverse_mass: free.map_or(0.0, |state| 1.0 / state.mass().max(1e-3)),
                ..Mover::fixed()
            });
            for (particle, point) in points.iter().enumerate() {
                if point.cmpgt(most_far).any() || point.cmplt(least).any() {
                    continue;
                }
                let found = collider
                    .shape()
                    .project_point(collider.position(), vector(*point), false);
                let surface = plain(found.point);
                let away = if found.is_inside {
                    surface - *point
                } else {
                    *point - surface
                };
                let distance = away.length();
                if (!found.is_inside && distance > reach) || touches.len() == most {
                    continue;
                }
                let mut surface = surface;
                let mut normal = if distance > 1e-5 { away / distance } else { Vec3::Y };
                let velocity = state.map_or(Vec3::ZERO, |state| plain(state.velocity_at_point(found.point)));
                if found.is_inside {
                    let before = outside[particle];
                    let from = before.truncate() + velocity * delta;
                    let entered = (before.w > 0.0).then(|| entry(collider, from, *point)).flatten();
                    if let Some((place, side)) = entered {
                        (surface, normal) = (place, side);
                    }
                    outside[particle] = if before.w > 0.0 {
                        before.truncate().extend(KEPT)
                    } else {
                        surface.extend(KEPT)
                    };
                }
                touches.push(Touch {
                    sample: particle,
                    mover,
                    place: surface + normal * THICKNESS,
                    normal,
                    velocity,
                    push: Vec3::ZERO,
                });
            }
        }
        for (place, point) in outside.iter_mut().zip(points) {
            if place.w != KEPT {
                *place = point.extend(1.0);
            }
        }
    }

    pub(crate) fn press(&mut self, body: usize, touches: &[Touch], strength: f32) {
        let body = &self.bodies[body];
        let Some(state) = self.world.bodies.get_mut(body.handle) else {
            return;
        };
        let whole = touches.iter().map(|touch| touch.push).sum::<Vec3>() * strength;
        let speed = whole.length() / state.mass().max(1e-3);
        if body.held.is_some() || speed <= 0.0 || (state.is_sleeping() && speed < WAKES) {
            return;
        }
        let strength = strength * (FASTEST_PUSH / speed).min(1.0);
        self.changed |= state.is_sleeping();
        for touch in touches.iter().filter(|touch| touch.push != Vec3::ZERO) {
            state.apply_impulse_at_point(vector(touch.push * -strength), vector(touch.place), true);
        }
    }
}
