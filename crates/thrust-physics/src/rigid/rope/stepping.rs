use super::chain::End;
use super::crossings::Crossings;
use super::{Held, Hold, Rope};
use crate::rigid::soft::solve::SUBSTEPS;
use crate::rigid::soft::touch::{Partner, plain};
use crate::rigid::{RigidBodies, STEP, vector};
use rapier3d::prelude::{Aabb, Collider, QueryFilter};
use thrust_core::math::{Affine3A, Vec3};

const STIRS: f32 = 0.1;
const PULLS: f32 = 0.5;
const GETS_USED: f32 = 0.1;
const SINKS: f32 = 0.25;
const FINEST: usize = 64;

impl RigidBodies {
    fn rope_ends(&self, rope: &Rope) -> [End; 2] {
        let nodes = &rope.chain.nodes;
        let first = [0, nodes.len() - 1].map(|index| nodes[index].place);
        [0, 1].map(|end| {
            let held = &rope.held[end];
            match held.hold {
                Hold::Free => End::free(),
                Hold::Place => End::led([first[end], held.local]),
                Hold::Body(body) => {
                    let body = &self.bodies[body];
                    let partner = Partner::of(Some(body.handle), &self.world.bodies);
                    let place = |(turn, middle)| {
                        Affine3A::from_rotation_translation(turn, middle).transform_point3(held.local)
                    };
                    if partner.moves() && body.held.is_none() {
                        End::carried(partner, place(body.now))
                    } else {
                        End::bound(partner, [place(body.before), place(body.now)])
                    }
                }
            }
        })
    }

    fn rope_wakes(&self, rope: &Rope, [low, high]: [Vec3; 2]) -> bool {
        let carried = rope.held.iter().any(|held| match held.hold {
            Hold::Body(body) => {
                let body = &self.bodies[body];
                body.before != body.now || body.held.is_some()
            }
            _ => false,
        });
        let world = &self.world;
        let seen = world.query_pipeline_with_filter(QueryFilter::default().exclude_sensors());
        let stirs = |collider: &Collider| {
            let body = collider.parent().and_then(|body| world.bodies.get(body));
            body.is_some_and(|body| !body.is_sleeping() && plain(body.linvel()).length() > STIRS)
        };
        let mut around = seen.intersect_aabb_conservative(Aabb::new(vector(low), vector(high)));
        carried || around.any(|(_, collider)| stirs(collider))
    }

    pub fn step_ropes(&mut self) {
        let mut ropes = std::mem::take(&mut self.ropes);
        let mut crossings = std::mem::take(&mut self.crossings);
        crossings.find(&mut ropes);
        let order = std::mem::take(&mut crossings.order);
        for group in order.chunk_by(|a, b| a.0 == b.0) {
            self.step_group(&mut ropes, group, &mut crossings);
        }
        crossings.order = order;
        self.ropes = ropes;
        self.crossings = crossings;
    }

    fn step_group(&mut self, ropes: &mut [Rope], group: &[(u32, u32)], crossings: &mut Crossings) {
        for (_, rope) in group {
            self.ready_rope(&mut ropes[*rope as usize]);
        }
        let awake = |ropes: &[Rope], rope: u32| (!ropes[rope as usize].asleep()).then_some(rope as usize);
        if group.iter().all(|(_, rope)| awake(ropes, *rope).is_none()) {
            return;
        }
        let (root, alone) = (group[0].0, group.len() == 1);
        let meets = crossings.meets(root);
        let fine = group
            .iter()
            .map(|(_, rope)| self.fineness(&ropes[*rope as usize], meets));
        let steps = fine.max().unwrap_or(SUBSTEPS);
        let delta = STEP / steps as f32;
        for step in 0..steps {
            let share = (step + 1) as f32 / steps as f32;
            crossings.begin(root, delta);
            for (_, rope) in group {
                if let Some(rope) = awake(ropes, *rope) {
                    ropes[rope].begin(self.pull, share, delta);
                }
            }
            for (_, rope) in group {
                if let Some(rope) = awake(ropes, *rope) {
                    crossings
                        .echoes
                        .take(ropes, rope, group, alone, |rope| rope.hold_together(delta));
                }
            }
            crossings.part(root, ropes);
            for (_, rope) in group {
                if let Some(rope) = awake(ropes, *rope) {
                    crossings
                        .echoes
                        .take(ropes, rope, group, alone, |rope| rope.keep_out(delta));
                    ropes[rope].settle(delta);
                }
            }
        }
        for (_, rope) in group {
            if let Some(rope) = awake(ropes, *rope) {
                ropes[rope].rest();
                self.finish_rope(&mut ropes[rope], delta);
            }
        }
    }

    fn ready_rope(&mut self, rope: &mut Rope) {
        let bounds = rope.sense();
        if rope.asleep() {
            if !self.rope_wakes(rope, bounds) {
                if rope.moving {
                    rope.show();
                }
                return;
            }
            rope.still = 0.0;
        }
        rope.touches.clear();
        let own = rope.held.map(|held| match held.hold {
            Hold::Body(body) => Some(self.bodies[body].handle),
            _ => None,
        });
        rope.ends = self.rope_ends(rope);
        let world = &self.world;
        let seen = world.query_pipeline_with_filter(QueryFilter::default().exclude_sensors());
        let area = Aabb::new(vector(bounds[0]), vector(bounds[1]));
        for (_, collider) in seen.intersect_aabb_conservative(area) {
            if collider
                .parent()
                .is_none_or(|parent| !own.contains(&Some(parent)))
            {
                let feel = [rope.desc.friction, 0.0];
                let (feelers, places) = (&rope.feelers, &rope.places);
                rope.touches
                    .find(feelers, places, feel, (collider, &self.fields), &world.bodies);
            }
        }
        rope.reels = rope.chain.reel(rope.desc.reel * STEP);
    }

    fn fineness(&self, rope: &Rope, meets: bool) -> usize {
        if !meets && rope.touches.list.is_empty() {
            return SUBSTEPS;
        }
        let weight = |held: &Held| match held.hold {
            Hold::Body(body) => self
                .world
                .bodies
                .get(self.bodies[body].handle)
                .map_or(0.0, |state| state.mass() * self.pull.length()),
            _ => 0.0,
        };
        let load = rope.held.iter().map(weight).fold(rope.chain.tension(), f32::max);
        let far = load * rope.chain.lightness() * STEP * STEP;
        let steps = (far / (rope.desc.radius * SINKS)).sqrt() as usize;
        steps.clamp(SUBSTEPS, FINEST).next_power_of_two()
    }

    fn finish_rope(&mut self, rope: &mut Rope, delta: f32) {
        let world = &mut self.world;
        let usual = delta * delta * SUBSTEPS as f32 / STEP;
        rope.touches
            .hand_over(&mut world.bodies, usual, &mut self.changed);
        let forces = rope.chain.end_forces();
        for ((end, held), force) in rope.ends.iter().zip(&mut rope.held).zip(forces) {
            let stirs = end.asleep().is_some_and(|mass| {
                let calm = held.calm.unwrap_or(force);
                held.calm = Some(calm + (force - calm) * GETS_USED);
                (force - calm).abs() > mass * self.pull.length() * PULLS
            });
            if stirs || end.carries() {
                held.calm = None;
                rope.still = 0.0;
            }
            end.hand_over(&mut world.bodies, self.pull, stirs, &mut self.changed);
            if let Hold::Body(body) = held.hold
                && end.carries()
                && !self.bodies[body].calm.is_calm()
                && let Some(state) = world.bodies.get_mut(self.bodies[body].handle)
            {
                state.activation_mut().time_since_can_sleep = 0.0;
            }
        }
        if rope.ends.iter().all(|end| end.asleep().is_none()) {
            rope.load = rope.chain.tension();
        }
        rope.show();
    }
}
