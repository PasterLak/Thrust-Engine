mod chain;
mod crossings;
mod echoes;
mod stepping;
mod tube;

use super::soft::lattice::Bound;
use super::soft::solve::Node;
use super::soft::touch::{Partner, Touches};
use super::{RigidBodies, STEP};
use chain::{Chain, End};
pub(super) use crossings::Crossings;
use thrust_core::math::Vec3;

const DROWSY: f32 = 0.04;
const PATIENCE: f32 = 0.5;
const MARGIN: f32 = 0.08;
const MOST_PIECES: usize = 512;
const BENDS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub enum Hold {
    #[default]
    Free,
    Place,
    Body(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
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

#[derive(Clone)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub(super) struct Rope {
    desc: RopeDesc,
    chain: Chain,
    feelers: Vec<Bound>,
    places: Vec<Vec3>,
    shown: [Vec<Vec3>; 2],
    touches: Touches,
    held: [Held; 2],
    ends: [End; 2],
    reels: bool,
    middle: Vec3,
    reach: f32,
    load: f32,
    still: f32,
    moving: bool,
}

#[derive(Clone, Copy)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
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
    let parts = pieces.max(BENDS);
    let points = |sag: f32| {
        (0..=parts).map(move |index| {
            let share = index as f32 / parts as f32;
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
    evenly(&points(low).collect::<Vec<_>>(), pieces)
}

fn evenly(points: &[Vec3], pieces: usize) -> Vec<Vec3> {
    let steps = || points.windows(2).map(|pair| pair[0].distance(pair[1]));
    let piece = steps().sum::<f32>() / pieces as f32;
    let (mut line, mut gone) = (Vec::with_capacity(pieces + 1), 0.0);
    line.push(points[0]);
    for (pair, step) in points.windows(2).zip(steps()) {
        while line.len() < pieces && gone + step >= piece * line.len() as f32 {
            let share = (piece * line.len() as f32 - gone) / step;
            line.push(pair[0].lerp(pair[1], share));
        }
        gone += step;
    }
    line.resize(pieces + 1, points[points.len() - 1]);
    line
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

    fn begin(&mut self, pull: Vec3, share: f32, delta: f32) {
        self.touches.begin(delta);
        self.chain.fall(pull, self.desc.damping, delta);
        for end in &mut self.ends {
            end.go(pull, share, delta);
        }
        self.chain.straighten(self.desc.stiffness);
        self.chain.loosen();
    }

    fn hold_together(&mut self, delta: f32) {
        self.chain.hold_together(&mut self.ends, delta);
    }

    fn keep_out(&mut self, delta: f32) {
        self.touches.keep_out(&self.feelers, &mut self.chain.nodes, delta);
    }

    fn settle(&mut self, delta: f32) {
        self.chain.feel(delta);
        self.chain.settle(delta);
        self.chain.tear(self.desc.strength);
    }

    fn rest(&mut self) {
        let speeds = self.chain.nodes.iter().map(|node| node.velocity.length_squared());
        if speeds.fold(0.0, f32::max) > DROWSY * DROWSY || self.touches.disturbed() || self.reels {
            self.still = 0.0;
        } else {
            self.still += STEP;
        }
    }

    fn partners(&mut self) -> impl Iterator<Item = &mut Partner> {
        let ends = self.ends.iter_mut().filter_map(End::partner);
        ends.chain(&mut self.touches.partners)
            .filter(|partner| partner.moves())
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
            ends: [End::free(), End::free()],
            reels: false,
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

    pub fn let_ropes_touch(&mut self, touch: bool) {
        self.crossings.on = touch;
        self.crossings.forget();
        self.wake_ropes();
        self.changed = true;
    }

    pub(super) fn ropes_rest(&self, passes: impl Fn(Vec3, f32) -> bool) -> bool {
        let rests = |rope: &Rope| rope.asleep() && !rope.moving && !passes(rope.middle, rope.reach);
        self.ropes.iter().all(rests)
    }

    pub(super) fn wake_ropes(&mut self) {
        self.ropes.iter_mut().for_each(|rope| rope.still = 0.0);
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
#[cfg(test)]
mod touching;
