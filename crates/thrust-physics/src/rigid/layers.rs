use super::{Contact, REST, RigidBodies, WALKER, groups, vector};
use rapier3d::prelude::{Group, InteractionGroups, QueryFilter, Ray};
use thrust_core::math::Vec3;

const FIRST: u32 = 2;

pub const MOST_LAYERS: u32 = 32 - FIRST;
pub const EVERY_LAYER: u32 = u32::MAX >> FIRST;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct Layers {
    pub on: u32,
    pub meets: u32,
}

pub(super) fn bits(layers: u32) -> Group {
    Group::from_bits_truncate((layers & EVERY_LAYER) << FIRST)
}

pub(super) fn among(layers: u32) -> QueryFilter<'static> {
    QueryFilter::default().groups(groups(Group::ALL, bits(layers)))
}

impl RigidBodies {
    pub fn set_layers(&mut self, body: usize, layers: Option<Layers>) {
        let wanted = layers.map_or(InteractionGroups::default(), |layers| {
            groups(bits(layers.on) | REST, bits(layers.meets) | WALKER)
        });
        let Some(state) = self.world.bodies.get_mut(self.bodies[body].handle) else {
            return;
        };
        state.wake_up(true);
        for collider in state.colliders() {
            if let Some(collider) = self.world.colliders.get_mut(*collider) {
                collider.set_collision_groups(wanted);
            }
        }
        self.changed = true;
    }

    pub fn aim(&self, origin: Vec3, direction: Vec3, reach: f32) -> Option<Contact> {
        let filter = QueryFilter::default().groups(groups(Group::ALL, REST));
        self.first_hit(origin, direction, reach, filter)
    }

    pub fn aim_among(&self, layers: u32, origin: Vec3, direction: Vec3, reach: f32) -> Option<Contact> {
        self.first_hit(origin, direction, reach, among(layers))
    }

    fn first_hit(
        &self,
        origin: Vec3,
        direction: Vec3,
        reach: f32,
        filter: QueryFilter<'_>,
    ) -> Option<Contact> {
        let ray = Ray::new(vector(origin), vector(direction));
        let (collider, hit) = self
            .world
            .query_pipeline_with_filter(filter)
            .cast_ray_and_get_normal(&ray, reach, true)?;
        let parent = self
            .world
            .colliders
            .get(collider)
            .and_then(|found| found.parent());
        Some(Contact {
            body: parent.and_then(|handle| self.bodies.iter().position(|body| body.handle == handle)),
            distance: hit.time_of_impact,
            normal: Vec3::from_array(hit.normal.to_array()),
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::{BodyDesc, Layers, RigidBodies, Shape};
    use thrust_core::math::{Quat, Vec3, vec3};

    const ALLIES: u32 = 1;
    const ENEMIES: u32 = 2;

    fn falling(first: Option<Layers>, second: Option<Layers>) -> (RigidBodies, [f32; 2]) {
        let mut bodies = RigidBodies::new(0.3, 1.7);
        bodies.add_wall(vec3(0.0, -0.5, 0.0), vec3(5.0, 0.5, 5.0), 0.0);
        let ball = Shape::ball(Vec3::ZERO, 0.25);
        let made = [(0.25, first), (1.5, second)].map(|(height, layers)| {
            let body = bodies.add(
                &ball,
                BodyDesc {
                    rotation: Quat::IDENTITY,
                    position: Vec3::Y * height,
                    mass: 1.0,
                    friction: 0.9,
                    bounce: 0.0,
                    drag: 4.0,
                    buoyancy: 0.0,
                },
            );
            bodies.set_layers(body, layers);
            body
        });
        for _ in 0..240 {
            bodies.advance(1.0 / 60.0, None, |_, _| {});
        }
        let heights = made.map(|body| bodies.place(body).translation.y);
        (bodies, heights)
    }

    #[test]
    fn bodies_meet_only_when_both_layers_want_it() {
        let ally = Layers {
            on: ALLIES,
            meets: ENEMIES,
        };
        let enemy = Layers {
            on: ENEMIES,
            meets: ALLIES,
        };
        let loner = Layers {
            on: ENEMIES,
            meets: 0,
        };
        let apart = |[low, high]: [f32; 2]| (high - low).abs();
        for (first, second) in [
            (None, None),
            (Some(ally), None),
            (Some(loner), None),
            (Some(ally), Some(enemy)),
        ] {
            let (_, heights) = falling(first, second);
            assert!(
                apart(heights) > 0.05 || heights[1] > 0.3,
                "{first:?} {second:?} {heights:?}"
            );
        }
        for (first, second) in [(ally, ally), (ally, loner)] {
            let (_, heights) = falling(Some(first), Some(second));
            assert!(apart(heights) < 0.01, "{first:?} {second:?} {heights:?}");
            assert!(heights[0] > 0.2, "the ground holds every layer: {heights:?}");
        }
    }

    #[test]
    fn a_ray_sees_the_layers_it_asks_for() {
        let ally = Layers { on: ALLIES, meets: 0 };
        let (bodies, _) = falling(
            Some(ally),
            Some(Layers {
                on: ENEMIES,
                meets: 0,
            }),
        );
        let from = vec3(-3.0, 0.25, 0.0);
        assert_eq!(
            bodies.aim_among(ALLIES, from, Vec3::X, 9.0).unwrap().body,
            Some(0)
        );
        assert_eq!(
            bodies.aim_among(ENEMIES, from, Vec3::X, 9.0).unwrap().body,
            Some(1)
        );
        assert!(bodies.aim_among(4, from, Vec3::X, 9.0).is_none());
        assert!(bodies.aim(from, Vec3::X, 9.0).is_some());
        assert_eq!(
            bodies.aim_among(4, Vec3::Y * 2.0, -Vec3::Y, 9.0).unwrap().body,
            None
        );
    }
}
