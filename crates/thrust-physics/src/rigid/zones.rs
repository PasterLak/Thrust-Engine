use super::{Place, RigidBodies, Shape, layers, pose};
use rapier3d::parry::query::intersection_test;
use rapier3d::prelude::{PhysicsWorld, QueryFilter, QueryFilterFlags, SharedShape};
use thrust_core::math::{Quat, Vec3};

const NOBODY: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub enum Visitor {
    Walker,
    Body(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct Crossing {
    pub zone: usize,
    pub visitor: Visitor,
    pub entered: bool,
}

#[derive(Clone)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
struct Zone {
    shape: SharedShape,
    center: Vec3,
    place: Place,
    layers: u32,
    inside: Vec<Visitor>,
}

#[derive(Clone, Default)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub(super) struct Zones {
    list: Vec<Option<Zone>>,
    crossings: Vec<Crossing>,
    owners: Vec<u32>,
    known: usize,
    seen: Vec<Visitor>,
    pub moved: bool,
}

impl Zone {
    fn look(&self, world: &PhysicsWorld, owners: &[u32], walker: bool, seen: &mut Vec<Visitor>) {
        seen.clear();
        seen.extend(walker.then_some(Visitor::Walker));
        let filter = QueryFilter {
            flags: QueryFilterFlags::EXCLUDE_FIXED,
            ..layers::among(self.layers)
        };
        let place = pose(self.place.0, self.place.1);
        for (_, collider) in world.intersect_shape(place, &*self.shape, filter) {
            let owner = collider.parent().and_then(|handle| {
                let index = handle.into_raw_parts().0 as usize;
                owners.get(index).copied().filter(|owner| *owner != NOBODY)
            });
            if let Some(owner) = owner.filter(|_| collider.is_enabled()) {
                seen.push(Visitor::Body(owner as usize));
            }
        }
        seen.sort_unstable();
        seen.dedup();
    }
}

impl Zones {
    pub fn begin(&mut self) {
        self.crossings.clear();
    }

    pub fn shift(&mut self, way: Vec3) {
        for zone in self.list.iter_mut().flatten() {
            zone.place.1 -= way;
        }
    }
}

impl RigidBodies {
    pub fn add_zone(&mut self, shape: &Shape, rotation: Quat, position: Vec3) -> usize {
        self.zones.list.push(Some(Zone {
            shape: shape.shape.clone(),
            center: shape.center,
            place: (rotation, position + rotation * shape.center),
            layers: layers::EVERY_LAYER,
            inside: Vec::new(),
        }));
        self.zones.moved = true;
        self.zones.list.len() - 1
    }

    pub fn move_zone(&mut self, zone: usize, rotation: Quat, position: Vec3) {
        if let Some(Some(zone)) = self.zones.list.get_mut(zone) {
            zone.place = (rotation, position + rotation * zone.center);
            self.zones.moved = true;
        }
    }

    pub fn set_zone_layers(&mut self, zone: usize, layers: u32) {
        if let Some(Some(zone)) = self.zones.list.get_mut(zone) {
            zone.layers = layers;
            self.zones.moved = true;
        }
    }

    pub fn remove_zone(&mut self, zone: usize) {
        if let Some(zone) = self.zones.list.get_mut(zone) {
            *zone = None;
        }
    }

    pub fn inside(&self, zone: usize) -> &[Visitor] {
        match self.zones.list.get(zone) {
            Some(Some(zone)) => &zone.inside,
            _ => &[],
        }
    }

    pub fn crossings(&self) -> &[Crossing] {
        &self.zones.crossings
    }

    pub(super) fn watch_zones(&mut self) {
        if self.zones.list.iter().all(Option::is_none) {
            return;
        }
        let zones = &mut self.zones;
        zones.moved = false;
        if zones.known != self.bodies.len() {
            for (index, body) in self.bodies.iter().enumerate().skip(zones.known) {
                let at = body.handle.into_raw_parts().0 as usize;
                if zones.owners.len() <= at {
                    zones.owners.resize(at + 1, NOBODY);
                }
                zones.owners[at] = index as u32;
            }
            zones.known = self.bodies.len();
        }
        let (half, radius) = self.walker_size;
        let walker = SharedShape::capsule_y(half, radius);
        let stands = pose(Quat::IDENTITY, self.walker_from);
        for (index, zone) in zones.list.iter_mut().enumerate() {
            let Some(zone) = zone else {
                continue;
            };
            let place = pose(zone.place.0, zone.place.1);
            let near = intersection_test(&place, &*zone.shape, &stands, &*walker);
            let near = near.is_ok_and(|meeting| meeting.intersecting);
            zone.look(&self.world, &zones.owners, near, &mut zones.seen);
            let mut note = |visitor: &Visitor, entered| {
                zones.crossings.push(Crossing {
                    zone: index,
                    visitor: *visitor,
                    entered,
                });
            };
            let (old, new) = (&zone.inside, &zones.seen);
            old.iter()
                .filter(|visitor| new.binary_search(visitor).is_err())
                .for_each(|visitor| note(visitor, false));
            new.iter()
                .filter(|visitor| old.binary_search(visitor).is_err())
                .for_each(|visitor| note(visitor, true));
            std::mem::swap(&mut zone.inside, &mut zones.seen);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BodyDesc, Layers};
    use thrust_core::math::{I64Vec3, vec3};
    use thrust_core::world::Shift;

    fn ball(bodies: &mut RigidBodies, position: Vec3) -> usize {
        let desc = BodyDesc {
            rotation: Quat::IDENTITY,
            position,
            mass: 1.0,
            friction: 0.9,
            bounce: 0.0,
            drag: 0.0,
            buoyancy: 0.0,
        };
        bodies.add(&Shape::ball(Vec3::ZERO, 0.1), desc)
    }

    fn run(bodies: &mut RigidBodies, frames: u32, feet: Option<Vec3>) -> Vec<Crossing> {
        let mut found = Vec::new();
        for _ in 0..frames {
            bodies.advance(1.0 / 60.0, feet, |_, _| {});
            found.extend_from_slice(bodies.crossings());
        }
        found
    }

    fn crossing(zone: usize, visitor: Visitor, entered: bool) -> Crossing {
        Crossing {
            zone,
            visitor,
            entered,
        }
    }

    #[test]
    fn a_falling_ball_enters_and_leaves_without_being_touched() {
        let mut free = RigidBodies::new(0.3, 1.7);
        let mut watched = free.clone();
        for bodies in [&mut free, &mut watched] {
            let ball = ball(bodies, Vec3::Y * 3.0);
            bodies.release(ball, Vec3::ZERO, Vec3::ZERO);
        }
        let zone = watched.add_zone(&Shape::ball(Vec3::ZERO, 0.5), Quat::IDENTITY, Vec3::Y * 1.0);
        let found = run(&mut watched, 60, None);
        run(&mut free, 60, None);
        let ball = Visitor::Body(0);
        assert_eq!(found, [crossing(zone, ball, true), crossing(zone, ball, false)]);
        assert_eq!(free.place(0), watched.place(0));
        assert!(watched.inside(zone).is_empty());
    }

    #[test]
    fn the_walker_and_resting_bodies_are_noticed_while_nothing_moves() {
        let mut bodies = RigidBodies::new(0.3, 1.7);
        bodies.add_wall(vec3(0.0, -0.5, 0.0), vec3(9.0, 0.5, 9.0), 0.0);
        ball(&mut bodies, vec3(5.0, 0.1, 0.0));
        run(&mut bodies, 120, Some(vec3(-5.0, 0.0, 0.0)));
        let zone = bodies.add_zone(&Shape::ball(Vec3::ZERO, 1.0), Quat::IDENTITY, Vec3::ZERO);
        assert_eq!(run(&mut bodies, 5, Some(vec3(-5.0, 0.0, 0.0))), []);
        let came = run(&mut bodies, 5, Some(Vec3::ZERO));
        assert_eq!(came, [crossing(zone, Visitor::Walker, true)]);
        bodies.move_zone(zone, Quat::IDENTITY, vec3(5.0, 0.0, 0.0));
        let moved = run(&mut bodies, 5, Some(Vec3::ZERO));
        let ball = Visitor::Body(0);
        assert_eq!(
            moved,
            [crossing(zone, Visitor::Walker, false), crossing(zone, ball, true)]
        );
        assert_eq!(bodies.inside(zone), [ball]);
        bodies.remove_zone(zone);
        assert_eq!(run(&mut bodies, 5, None), []);
        assert!(bodies.inside(zone).is_empty());
    }

    #[test]
    fn a_zone_sees_its_layers_and_moves_with_the_origin() {
        let mut bodies = RigidBodies::new(0.3, 1.7);
        bodies.add_wall(vec3(0.0, -0.5, 0.0), vec3(9.0, 0.5, 9.0), 0.0);
        for (step, on) in [1, 2].into_iter().enumerate() {
            let ball = ball(&mut bodies, vec3(step as f32 * 0.4, 0.1, 0.0));
            bodies.set_layers(ball, Some(Layers { on, meets: 0 }));
        }
        let zone = bodies.add_zone(&Shape::ball(Vec3::ZERO, 1.0), Quat::IDENTITY, Vec3::ZERO);
        bodies.set_zone_layers(zone, 2);
        assert_eq!(
            run(&mut bodies, 30, None),
            [crossing(zone, Visitor::Body(1), true)]
        );
        bodies.shift(Shift(I64Vec3::new(1, 0, 0)));
        assert_eq!(run(&mut bodies, 30, None), []);
    }
}
