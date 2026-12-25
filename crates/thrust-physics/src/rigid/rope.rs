mod chain;
mod tube;

use super::soft::lattice::Bound;
use super::soft::solve::{Node, SUBSTEPS};
use super::soft::touch::{Partner, Touches, plain};
use super::{RigidBodies, STEP, vector};
use chain::{Chain, End};
use rapier3d::prelude::{Aabb, Collider, QueryFilter};
use thrust_core::math::{Affine3A, Vec3};

const DROWSY: f32 = 0.04;
const PATIENCE: f32 = 0.5;
const STIRS: f32 = 0.1;
const MARGIN: f32 = 0.08;
const MOST_PIECES: usize = 512;
const PULLS: f32 = 0.5;
const GETS_USED: f32 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Hold {
    #[default]
    Free,
    Place,
    Body(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RopeDesc {
    pub ends: [Vec3; 2],
    pub holds: [Hold; 2],
    pub length: f32,
    pub pieces: usize,
    pub radius: f32,
    pub mass: f32,
    pub friction: f32,
    pub damping: f32,
    pub stiffness: f32,
    pub stretch: f32,
    pub strength: f32,
    pub reel: f32,
}

pub(super) struct Rope {
    desc: RopeDesc,
    chain: Chain,
    feelers: Vec<Bound>,
    places: Vec<Vec3>,
    shown: [Vec<Vec3>; 2],
    touches: Touches,
    held: [Held; 2],
    middle: Vec3,
    reach: f32,
    load: f32,
    still: f32,
    moving: bool,
}

#[derive(Clone, Copy)]
struct Held {
    hold: Hold,
    local: Vec3,
    calm: Option<f32>,
}

impl Default for RopeDesc {
    fn default() -> Self {
        Self {
            ends: [Vec3::ZERO, Vec3::NEG_Y],
            holds: [Hold::Place, Hold::Free],
            length: 0.0,
            pieces: 24,
            radius: 0.015,
            mass: 0.5,
            friction: 0.7,
            damping: 0.4,
            stiffness: 0.0,
            stretch: 3e-6,
            strength: f32::INFINITY,
            reel: 2.0,
        }
    }
}

fn hung(desc: &RopeDesc, length: f32, pieces: usize) -> Vec<Vec3> {
    let [from, to] = desc.ends;
    let points = |sag: f32| {
        (0..=pieces).map(move |index| {
            let share = index as f32 / pieces as f32;
            from.lerp(to, share) - Vec3::Y * (4.0 * sag * share * (1.0 - share))
        })
    };
    let long = |sag: f32| {
        let steps = points(sag).zip(points(sag).skip(1));
        steps.map(|(a, b)| a.distance(b)).sum::<f32>()
    };
    let (mut low, mut high) = (0.0, length);
    for _ in 0..24 {
        let middle = (low + high) * 0.5;
        if long(middle) < length {
            low = middle;
        } else {
            high = middle;
        }
    }
    points(low).collect()
}

fn feelers(pieces: usize) -> Vec<Bound> {
    let feeler = |index: usize, share: f32| {
        let mut shares = [0.0; 8];
        (shares[0], shares[1]) = (1.0 - share, share);
        let other = (index + 1).min(pieces) as u16;
        Bound {
            nodes: [index as u16, other, other, other, other, other, other, other],
            shares,
        }
    };
    let whole = (0..=pieces).map(|index| feeler(index, 0.0));
    whole.chain((0..pieces).map(|index| feeler(index, 0.5))).collect()
}

impl Rope {
    fn asleep(&self) -> bool {
        self.still >= PATIENCE
    }

    fn sense(&mut self) -> [Vec3; 2] {
        let nodes = &self.chain.nodes;
        self.places.clear();
        self.places
            .extend(self.feelers.iter().map(|feeler| feeler.place(nodes)));
        let edges = [Vec3::INFINITY, Vec3::NEG_INFINITY];
        let grown = |[low, high]: [Vec3; 2], place: &Vec3| [low.min(*place), high.max(*place)];
        let [low, high] = self.places.iter().fold(edges, grown);
        self.middle = (low + high) * 0.5;
        self.reach = low.distance(high) * 0.5;
        [low - MARGIN - self.desc.radius, high + MARGIN + self.desc.radius]
    }

    fn show(&mut self) {
        self.moving = !self.asleep() || self.shown[0] != self.shown[1];
        self.shown.swap(0, 1);
        self.shown[1].clear();
        self.shown[1].extend(self.chain.nodes.iter().map(|node| node.place));
    }

    fn step(&mut self, pull: Vec3, ends: &mut [End; 2]) {
        let delta = STEP / SUBSTEPS as f32;
        let reels = self.chain.reel(self.desc.reel * STEP);
        for step in 0..SUBSTEPS {
            self.touches.begin(delta);
            self.chain.fall(pull, self.desc.damping, delta);
            for end in &mut *ends {
                end.go(pull, (step + 1) as f32 / SUBSTEPS as f32, delta);
            }
            self.chain.straighten(self.desc.stiffness);
            self.chain.hold_together(ends, delta);
            self.touches.keep_out(&self.feelers, &mut self.chain.nodes, delta);
            self.chain.settle(delta);
            self.chain.tear(self.desc.strength);
        }
        let speeds = self.chain.nodes.iter().map(|node| node.velocity.length_squared());
        if speeds.fold(0.0, f32::max) > DROWSY * DROWSY || self.touches.disturbed() || reels {
            self.still = 0.0;
        } else {
            self.still += STEP;
        }
    }
}

impl RigidBodies {
    pub fn add_rope(&mut self, desc: &RopeDesc) -> usize {
        let pieces = desc.pieces.clamp(1, MOST_PIECES);
        let length = desc.length.max(desc.ends[0].distance(desc.ends[1])).max(1e-3);
        let points = hung(desc, length, pieces);
        let held = [0, 1].map(|end| Held {
            hold: desc.holds[end],
            local: match desc.holds[end] {
                Hold::Body(body) => {
                    let (turn, middle) = self.bodies[body].now;
                    turn.inverse() * (desc.ends[end] - middle)
                }
                _ => desc.ends[end],
            },
            calm: None,
        });
        let feelers = feelers(pieces);
        let mut rope = Rope {
            desc: *desc,
            chain: Chain::new(&points, length, desc),
            places: Vec::with_capacity(feelers.len()),
            feelers,
            shown: [points.clone(), points],
            touches: Touches::thick(desc.radius),
            held,
            middle: Vec3::ZERO,
            reach: 0.0,
            load: 0.0,
            still: 0.0,
            moving: true,
        };
        rope.sense();
        self.ropes.push(rope);
        desc.holds.into_iter().for_each(|hold| self.wake_held(hold));
        self.changed = true;
        self.ropes.len() - 1
    }

    fn wake_held(&mut self, hold: Hold) {
        if let Hold::Body(body) = hold
            && let Some(state) = self.world.bodies.get_mut(self.bodies[body].handle)
        {
            state.wake_up(true);
        }
    }

    fn stir_rope(&mut self, rope: usize) -> &mut Rope {
        self.changed = true;
        let rope = &mut self.ropes[rope];
        rope.still = 0.0;
        rope
    }

    pub fn set_rope_length(&mut self, rope: usize, length: f32) {
        self.stir_rope(rope).chain.set_length(length.max(1e-3));
    }

    pub fn rope_length(&self, rope: usize) -> f32 {
        self.ropes[rope].chain.length()
    }

    pub fn hold_rope(&mut self, rope: usize, end: usize, hold: Hold) {
        let nodes = &self.ropes[rope].chain.nodes;
        let place = nodes[if end == 0 { 0 } else { nodes.len() - 1 }].place;
        let local = match hold {
            Hold::Body(body) => {
                let (turn, middle) = self.bodies[body].now;
                turn.inverse() * (place - middle)
            }
            _ => place,
        };
        self.wake_held(hold);
        self.stir_rope(rope).held[end.min(1)] = Held {
            hold,
            local,
            calm: None,
        };
    }

    pub fn move_rope_end(&mut self, rope: usize, end: usize, place: Vec3) {
        let held = &mut self.stir_rope(rope).held[end.min(1)];
        if held.hold == Hold::Place {
            held.local = place;
        }
    }

    pub fn cut_rope(&mut self, rope: usize, near: Vec3) -> bool {
        self.stir_rope(rope).chain.cut(near)
    }

    pub fn rope_is_whole(&self, rope: usize) -> bool {
        self.ropes[rope].chain.is_whole()
    }

    pub fn rope_tension(&self, rope: usize) -> f32 {
        self.ropes[rope].load
    }

    pub fn rope_moves(&self, rope: usize) -> bool {
        self.ropes[rope].moving
    }

    pub fn rope_points(&self, rope: usize) -> impl ExactSizeIterator<Item = Vec3> + Clone + '_ {
        let blend = (self.pending / STEP).clamp(0.0, 1.0);
        let [before, now] = &self.ropes[rope].shown;
        let pairs = before.iter().zip(now);
        pairs.map(move |(before, now)| before.lerp(*now, blend))
    }

    pub(super) fn ropes_rest(&self, passes: impl Fn(Vec3, f32) -> bool) -> bool {
        let rests = |rope: &Rope| rope.asleep() && !rope.moving && !passes(rope.middle, rope.reach);
        self.ropes.iter().all(rests)
    }

    pub(super) fn wake_ropes(&mut self) {
        self.ropes.iter_mut().for_each(|rope| rope.still = 0.0);
    }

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

    pub(super) fn step_ropes(&mut self) {
        let mut ropes = std::mem::take(&mut self.ropes);
        for rope in &mut ropes {
            let bounds = rope.sense();
            if rope.asleep() {
                if !self.rope_wakes(rope, bounds) {
                    if rope.moving {
                        rope.show();
                    }
                    continue;
                }
                rope.still = 0.0;
            }
            rope.touches.clear();
            let own = rope.held.map(|held| match held.hold {
                Hold::Body(body) => Some(self.bodies[body].handle),
                _ => None,
            });
            let mut ends = self.rope_ends(rope);
            let world = &mut self.world;
            let seen = world.query_pipeline_with_filter(QueryFilter::default().exclude_sensors());
            let area = Aabb::new(vector(bounds[0]), vector(bounds[1]));
            for (_, collider) in seen.intersect_aabb_conservative(area) {
                if collider
                    .parent()
                    .is_none_or(|parent| !own.contains(&Some(parent)))
                {
                    let feel = [rope.desc.friction, 0.0];
                    let (feelers, places) = (&rope.feelers, &rope.places);
                    rope.touches.find(feelers, places, feel, collider, &world.bodies);
                }
            }
            rope.step(self.pull, &mut ends);
            let delta = STEP / SUBSTEPS as f32;
            rope.touches
                .hand_over(&mut world.bodies, delta, &mut self.changed);
            let forces = rope.chain.end_forces();
            for ((end, held), force) in ends.iter().zip(&mut rope.held).zip(forces) {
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
            if ends.iter().all(|end| end.asleep().is_none()) {
                rope.load = rope.chain.tension();
            }
            rope.show();
        }
        self.ropes = ropes;
    }

    pub(super) fn shift_ropes(&mut self, way: Vec3) {
        for rope in &mut self.ropes {
            for place in rope.shown.iter_mut().flatten() {
                *place -= way;
            }
            for Node { place, before, .. } in &mut rope.chain.nodes {
                *place -= way;
                *before -= way;
            }
            for held in &mut rope.held {
                if !matches!(held.hold, Hold::Body(_)) {
                    held.local -= way;
                }
            }
            rope.middle -= way;
        }
    }
}

#[cfg(test)]
mod tests;
