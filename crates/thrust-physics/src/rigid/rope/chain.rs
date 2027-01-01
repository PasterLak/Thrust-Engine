use super::RopeDesc;
use crate::rigid::soft::solve::Node;
use crate::rigid::soft::touch::Partner;
use crate::rigid::{STEP, vector};
use rapier3d::prelude::RigidBodySet;
use thrust_core::math::Vec3;

const FASTEST: f32 = 60.0;
const ROUNDS: usize = 4;
const CLOSE: f32 = 1e-5;
const EVENS: f32 = 0.2;

#[derive(Clone)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct End {
    partner: Option<Partner>,
    way: Option<[Vec3; 2]>,
    place: Vec3,
}

#[derive(Clone, Copy, Default)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
struct Link {
    way: Vec3,
    over: f32,
    own: f32,
    slope: f32,
    push: f32,
    whole: f32,
}

#[derive(Clone)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct Chain {
    pub nodes: Vec<Node>,
    links: Vec<Link>,
    joined: Vec<bool>,
    piece: f32,
    wanted: f32,
    lightness: f32,
    stretch: f32,
    forces: Vec<f32>,
}

impl End {
    pub fn free() -> Self {
        Self {
            partner: None,
            way: None,
            place: Vec3::ZERO,
        }
    }

    pub fn led(way: [Vec3; 2]) -> Self {
        Self {
            way: Some(way),
            ..Self::free()
        }
    }

    pub fn bound(partner: Partner, way: [Vec3; 2]) -> Self {
        Self {
            partner: Some(partner),
            ..Self::led(way)
        }
    }

    pub fn carried(partner: Partner, place: Vec3) -> Self {
        Self {
            partner: Some(partner),
            way: None,
            place,
        }
    }

    pub fn partner(&mut self) -> Option<&mut Partner> {
        self.partner.as_mut().filter(|_| self.way.is_none())
    }

    pub fn carries(&self) -> bool {
        self.partner.is_some() && self.way.is_none()
    }

    pub fn go(&mut self, pull: Vec3, share: f32, delta: f32) {
        if let Some([from, to]) = self.way {
            self.place = from.lerp(to, share);
        } else if let Some(partner) = &mut self.partner {
            partner.fall(pull * delta);
            partner.go(delta);
        }
    }

    fn now(&self) -> Option<Vec3> {
        match (&self.partner, self.way) {
            (Some(partner), None) => Some(self.place + partner.gone(self.place)),
            (_, Some(_)) => Some(self.place),
            _ => None,
        }
    }

    fn give(&self, way: Vec3) -> f32 {
        let partner = self.partner.as_ref().filter(|_| self.way.is_none());
        partner.map_or(0.0, |partner| partner.give(self.place, way))
    }

    fn shove(&mut self, impulse: Vec3, delta: f32) {
        if self.way.is_none()
            && let Some(partner) = &mut self.partner
        {
            partner.shove(self.place, impulse, delta);
        }
    }

    pub fn asleep(&self) -> Option<f32> {
        self.partner.as_ref().and_then(Partner::asleep)
    }

    pub fn hand_over(&self, bodies: &mut RigidBodySet, pull: Vec3, stirs: bool, pushed: &mut bool) {
        let Some(partner) = &self.partner else {
            return;
        };
        partner.hand_over(bodies, stirs, pushed);
        if self.carries()
            && let Some(state) = partner.handle().and_then(|handle| bodies.get_mut(handle))
        {
            state.set_linvel(state.linvel() - vector(pull * STEP), false);
        }
    }
}

impl Chain {
    pub fn new(points: &[Vec3], length: f32, desc: &RopeDesc) -> Self {
        let lightness = points.len() as f32 / desc.mass.max(1e-3);
        let nodes = points.iter().map(|place| Node {
            place: *place,
            before: *place,
            velocity: Vec3::ZERO,
            lightness,
        });
        let pieces = points.len() - 1;
        Self {
            nodes: nodes.collect(),
            links: vec![Link::default(); pieces],
            joined: vec![true; pieces],
            piece: length / pieces as f32,
            wanted: length / pieces as f32,
            lightness,
            stretch: desc.stretch.max(1e-8),
            forces: vec![0.0; pieces],
        }
    }

    pub fn lightness(&self) -> f32 {
        self.lightness
    }

    pub fn piece(&self) -> f32 {
        self.piece
    }

    pub fn set_length(&mut self, length: f32) {
        self.wanted = length / self.links.len() as f32;
    }

    pub fn reel(&mut self, far: f32) -> bool {
        let most = far / self.links.len() as f32;
        self.piece += (self.wanted - self.piece).clamp(-most, most);
        self.piece != self.wanted
    }

    pub fn joined(&self) -> &[bool] {
        &self.joined
    }

    pub fn is_whole(&self) -> bool {
        self.joined.iter().all(|joined| *joined)
    }

    pub fn tension(&self) -> f32 {
        self.forces.iter().copied().fold(0.0, f32::max)
    }

    pub fn end_forces(&self) -> [f32; 2] {
        [self.forces[0], self.forces[self.forces.len() - 1]]
    }

    pub fn cut(&mut self, near: Vec3) -> bool {
        let away = |index: usize| {
            let middle = (self.nodes[index].place + self.nodes[index + 1].place) * 0.5;
            middle.distance_squared(near)
        };
        let links = (0..self.links.len()).filter(|index| self.joined[*index]);
        let nearest = links.min_by(|a, b| away(*a).total_cmp(&away(*b)));
        if let Some(index) = nearest {
            (self.joined[index], self.forces[index]) = (false, 0.0);
        }
        nearest.is_some()
    }

    pub fn tear(&mut self, strength: f32) {
        let worst = (0..self.forces.len()).max_by(|a, b| self.forces[*a].total_cmp(&self.forces[*b]));
        if let Some(index) = worst.filter(|index| self.forces[*index] > strength) {
            (self.joined[index], self.forces[index]) = (false, 0.0);
        }
    }

    pub fn fall(&mut self, pull: Vec3, damping: f32, delta: f32) {
        let kept = (-damping * delta).exp();
        for node in &mut self.nodes {
            node.before = node.place;
            node.velocity = ((node.velocity + pull * delta) * kept).clamp_length_max(FASTEST);
            node.place += node.velocity * delta;
        }
    }

    pub fn straighten(&mut self, stiffness: f32) {
        if stiffness <= 0.0 {
            return;
        }
        for index in 1..self.nodes.len() - 1 {
            if self.joined[index - 1] && self.joined[index] {
                let middle = (self.nodes[index - 1].place + self.nodes[index + 1].place) * 0.5;
                let away = (middle - self.nodes[index].place) * (stiffness.min(1.0) * 0.5);
                self.nodes[index].place += away;
                self.nodes[index - 1].place -= away * 0.5;
                self.nodes[index + 1].place -= away * 0.5;
            }
        }
    }

    pub fn loosen(&mut self) {
        self.links.iter_mut().for_each(|link| link.whole = 0.0);
    }

    pub fn hold_together(&mut self, ends: &mut [End; 2], delta: f32) {
        for _ in 0..ROUNDS {
            self.meet(ends);
            if self.measure(delta) < self.piece * CLOSE {
                break;
            }
            self.solve(ends);
            self.pull(ends, delta);
        }
        self.meet(ends);
    }

    pub fn feel(&mut self, delta: f32) {
        for (force, link) in self.forces.iter_mut().zip(&self.links) {
            *force += (link.whole / (delta * delta) - *force) * EVENS;
        }
    }

    fn meet(&mut self, ends: &[End; 2]) {
        let last = self.nodes.len() - 1;
        for (end, index) in ends.iter().zip([0, last]) {
            let node = &mut self.nodes[index];
            match end.now() {
                Some(place) => (node.place, node.lightness) = (place, 0.0),
                None => node.lightness = self.lightness,
            }
        }
    }

    fn softness(&self, delta: f32) -> f32 {
        self.stretch * self.piece / (delta * delta)
    }

    fn measure(&mut self, delta: f32) -> f32 {
        let softness = self.softness(delta);
        let mut worst = 0.0_f32;
        let joints = self.nodes.windows(2).zip(&self.joined);
        for (link, (near, joined)) in self.links.iter_mut().zip(joints) {
            let far = near[1].place - near[0].place;
            let long = far.length().max(1e-6);
            link.way = far / long;
            link.own = softness;
            link.over = if *joined {
                long - self.piece - softness * link.whole
            } else {
                0.0
            };
            worst = worst.max(link.over.abs());
        }
        worst
    }

    fn solve(&mut self, ends: &[End; 2]) {
        let count = self.links.len();
        let (mut before, mut slope) = (Link::default(), 0.0);
        for index in 0..count {
            let mut link = self.links[index];
            let joined = self.joined[index];
            let mut own = link.own + self.nodes[index].lightness + self.nodes[index + 1].lightness;
            if index == 0 {
                own += ends[0].give(link.way);
            }
            if index + 1 == count {
                own += ends[1].give(link.way);
            }
            let bend = |node: usize, a: Vec3, b: Vec3| -self.nodes[node].lightness * a.dot(b);
            let side = if joined && index > 0 && self.joined[index - 1] {
                bend(index, link.way, before.way)
            } else {
                0.0
            };
            let rest = if joined { own - side * slope } else { 1.0 };
            link.push = (link.over - side * before.push) / rest;
            slope = if joined && index + 1 < count && self.joined[index + 1] {
                bend(index + 1, link.way, self.links[index + 1].way) / rest
            } else {
                0.0
            };
            link.slope = slope;
            self.links[index] = link;
            before = link;
        }
        for index in (0..count - 1).rev() {
            self.links[index].push -= self.links[index].slope * self.links[index + 1].push;
        }
    }

    fn pull(&mut self, ends: &mut [End; 2], delta: f32) {
        for (index, link) in self.links.iter_mut().enumerate() {
            let push = link.way * link.push;
            let [near, far] = [index, index + 1].map(|index| self.nodes[index].lightness);
            self.nodes[index].place += push * near;
            self.nodes[index + 1].place -= push * far;
            let before = link.whole.max(0.0);
            link.whole += link.push;
            link.push = link.whole.max(0.0) - before;
        }
        let last = self.links.len() - 1;
        for (end, (index, side)) in [(0, 1.0), (last, -1.0)].into_iter().enumerate() {
            let link = &self.links[index];
            let stood = ends[end]
                .partner()
                .map(|partner| (partner.handle(), partner.stand()));
            ends[end].shove(link.way * (link.push * side / delta), delta);
            let now = ends[end].partner().map(|partner| partner.stand());
            if let (Some((handle, stood)), Some(now), Some(twin)) = (stood, now, ends[1 - end].partner())
                && twin.handle() == handle
            {
                twin.echo([0, 1, 2, 3].map(|part| now[part] - stood[part]));
            }
        }
    }

    pub fn settle(&mut self, delta: f32) {
        for node in &mut self.nodes {
            node.velocity = (node.place - node.before) / delta;
        }
    }
}
