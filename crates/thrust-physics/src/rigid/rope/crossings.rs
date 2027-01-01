use super::Rope;
use super::echoes::Echoes;
use crate::rigid::STEP;
use crate::rigid::soft::solve::Node;
use thrust_core::math::{Vec3, Vec4, vec4};

const MOST: usize = 8192;
const NEAR: f32 = 0.005;
const APART: f32 = 4.0;
const LEAVES: f32 = 1.0;
const UNSURE: f32 = 1e-4;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
struct Pair {
    ropes: [u32; 2],
    pieces: [u16; 2],
}

#[derive(Clone, Copy)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
struct Crossing {
    pair: Pair,
    group: u32,
    thick: f32,
    grip: f32,
    normal: Vec3,
    tips: [[f32; 2]; 2],
    wanted: f32,
    push: f32,
    nodes: [u32; 2],
    until: f32,
}

#[derive(Clone, Copy)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
struct Sliver {
    low: f32,
    high: f32,
    order: u32,
    asleep: bool,
    least: Vec4,
    most: Vec4,
}

#[derive(Clone, Copy)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
struct Place {
    rope: u32,
    piece: u16,
    skips: u16,
}

#[derive(Clone)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
struct Meeting {
    shares: [f32; 2],
    away: Vec3,
    long: f32,
}

#[derive(Clone, Default)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct Crossings {
    pub on: bool,
    list: Vec<Crossing>,
    known: Vec<Crossing>,
    slivers: Vec<Sliver>,
    places: Vec<Place>,
    close: Vec<u64>,
    roots: Vec<u32>,
    travels: Travels,
    pub order: Vec<(u32, u32)>,
    pub echoes: Echoes,
}

fn nodes(ropes: &[Rope]) -> usize {
    ropes.iter().map(|rope| rope.chain.nodes.len()).sum()
}

#[derive(Clone, Default)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
struct Travels {
    first: Vec<u32>,
    seen: Vec<Vec3>,
    gone: Vec<f32>,
}

impl Travels {
    fn begin(&mut self, ropes: &[Rope]) {
        self.first.clear();
        self.seen.clear();
        self.seen.reserve_exact(nodes(ropes));
        for rope in ropes {
            self.first.push(self.seen.len() as u32);
            self.seen.extend(rope.chain.nodes.iter().map(|node| node.place));
        }
        self.gone.clear();
        self.gone.reserve_exact(self.seen.len());
        self.gone.resize(self.seen.len(), 0.0);
    }

    fn follow(&mut self, rope: usize, nodes: &[Node]) {
        let from = self.first[rope] as usize;
        let known = self.seen[from..].iter_mut().zip(&mut self.gone[from..]);
        for (node, (seen, gone)) in nodes.iter().zip(known) {
            *gone += node.place.distance(*seen);
            *seen = node.place;
        }
    }

    fn of(&self, pieces: [u32; 2]) -> f32 {
        let far = |piece: u32| self.gone[piece as usize].max(self.gone[piece as usize + 1]);
        far(pieces[0]) + far(pieces[1])
    }
}

fn meet([a, b]: [Vec3; 2], [c, d]: [Vec3; 2]) -> Meeting {
    let (along, other, between) = (b - a, d - c, a - c);
    let (e, f) = (
        along.length_squared().max(1e-12),
        other.length_squared().max(1e-12),
    );
    let (g, h, i) = (along.dot(between), other.dot(between), along.dot(other));
    let flat = e * f - i * i;
    let first = if flat > 1e-6 * e * f {
        ((i * h - g * f) / flat).clamp(0.0, 1.0)
    } else {
        0.5
    };
    let second = ((i * first + h) / f).clamp(0.0, 1.0);
    let first = ((i * second - g) / e).clamp(0.0, 1.0);
    let away = c + other * second - a - along * first;
    Meeting {
        shares: [first, second],
        away,
        long: away.length(),
    }
}

fn joins(known: &[Crossing], at: &mut usize, pair: Pair) -> Option<Crossing> {
    *at += known[*at..]
        .iter()
        .take_while(|crossing| crossing.pair < pair)
        .count();
    known.get(*at).filter(|crossing| crossing.pair == pair).copied()
}

fn root(roots: &mut [u32], mut rope: u32) -> u32 {
    while roots[rope as usize] != rope {
        roots[rope as usize] = roots[roots[rope as usize] as usize];
        rope = roots[rope as usize];
    }
    rope
}

fn ends(nodes: &[Node], piece: u16, place: impl Fn(&Node) -> Vec3) -> [Vec3; 2] {
    let piece = piece as usize;
    [place(&nodes[piece]), place(&nodes[piece + 1])]
}

impl Pair {
    fn meet(&self, ropes: &[Rope]) -> Meeting {
        let [a, b] = [0, 1].map(|side| {
            let nodes = &ropes[self.ropes[side] as usize].chain.nodes;
            ends(nodes, self.pieces[side], |node| node.place)
        });
        meet(a, b)
    }

    fn lightness(&self, ropes: &[Rope], shares: [f32; 2]) -> f32 {
        let side = |side: usize| {
            let rope = &ropes[self.ropes[side] as usize];
            if rope.asleep() {
                return 0.0;
            }
            let (piece, share) = (self.pieces[side] as usize, shares[side]);
            let nodes = &rope.chain.nodes;
            let near = (1.0 - share) * (1.0 - share) * nodes[piece].lightness;
            near + share * share * nodes[piece + 1].lightness
        };
        side(0) + side(1)
    }

    fn gone(&self, ropes: &[Rope], shares: [f32; 2]) -> Vec3 {
        let [a, b] = [0, 1].map(|side| {
            let nodes = &ropes[self.ropes[side] as usize].chain.nodes;
            let [near, far] = ends(nodes, self.pieces[side], |node| node.place - node.before);
            near.lerp(far, shares[side])
        });
        b - a
    }

    fn part(&self, ropes: &mut [Rope], shares: [f32; 2], push: Vec3, gone: (&mut Travels, [u32; 2])) {
        let (travels, first) = gone;
        let long = push.length();
        for (side, sign) in [(0, -1.0), (1, 1.0)] {
            let rope = &mut ropes[self.ropes[side] as usize];
            if rope.asleep() {
                continue;
            }
            let (piece, share) = (self.pieces[side] as usize, shares[side]);
            for (end, share) in [(0, 1.0 - share), (1, share)] {
                let node = &mut rope.chain.nodes[piece + end];
                node.place += push * (sign * share * node.lightness);
                travels.gone[first[side] as usize + end] += long * share * node.lightness;
            }
        }
    }
}

impl Crossing {
    fn look(&mut self, meeting: &Meeting) -> f32 {
        let within = |side: usize| (self.tips[side][0]..=self.tips[side][1]).contains(&meeting.shares[side]);
        let inside = within(0) && within(1);
        let turned = meeting.away.dot(self.normal) < 0.0;
        let through = inside && turned;
        if meeting.long > 1e-6 {
            let way = meeting.away / meeting.long;
            self.normal = if through { -way } else { way };
        }
        if through { -meeting.long } else { meeting.long }
    }

    fn part(&mut self, ropes: &mut [Rope], travels: &mut Travels) {
        let gone = travels.of(self.nodes);
        if gone < self.until {
            self.push = 0.0;
            return;
        }
        let meeting = self.pair.meet(ropes);
        let long = self.look(&meeting);
        self.push = 0.0;
        if long >= self.wanted {
            self.until = gone + (long - self.thick).min(long * 0.5) - UNSURE;
            return;
        }
        let light = self.pair.lightness(ropes, meeting.shares);
        if light <= 0.0 {
            return;
        }
        self.push = (self.wanted - long) / light;
        let nodes = self.nodes;
        let push = self.normal * self.push;
        self.pair.part(ropes, meeting.shares, push, (travels, nodes));
        let slid = self.pair.gone(ropes, meeting.shares);
        let slid = slid - self.normal * slid.dot(self.normal);
        let drag = (slid / light).clamp_length_max(self.push * self.grip);
        self.pair.part(ropes, meeting.shares, -drag, (travels, nodes));
    }
}

impl Crossings {
    pub fn find(&mut self, ropes: &mut [Rope]) {
        self.roots.clear();
        self.roots.extend(0..ropes.len() as u32);
        if self.on {
            self.wake(ropes);
            self.gather(ropes);
            self.sweep(ropes);
            self.travels.begin(ropes);
            for crossing in &self.list {
                let [a, b] = crossing.pair.ropes.map(|rope| root(&mut self.roots, rope));
                self.roots[a.max(b) as usize] = a.min(b);
            }
            for crossing in &mut self.list {
                crossing.group = root(&mut self.roots, crossing.pair.ropes[0]);
                let first = crossing.pair.ropes.map(|rope| self.travels.first[rope as usize]);
                crossing.nodes = [0, 1].map(|side| first[side] + u32::from(crossing.pair.pieces[side]));
                crossing.until = f32::NEG_INFINITY;
            }
            self.list
                .sort_unstable_by_key(|crossing| (crossing.group, crossing.pair));
        }
        self.order.clear();
        for rope in 0..ropes.len() as u32 {
            let root = root(&mut self.roots, rope);
            self.order.push((root, rope));
        }
        self.order.sort_unstable();
    }

    pub fn forget(&mut self) {
        self.list.clear();
        self.known.clear();
    }

    fn wake(&self, ropes: &mut [Rope]) {
        for crossing in self.list.iter().filter(|crossing| crossing.push > 0.0) {
            let [a, b] = crossing.pair.ropes.map(|rope| rope as usize);
            if ropes[a].still == 0.0 && ropes[b].asleep() {
                ropes[b].still = 0.0;
            } else if ropes[b].still == 0.0 && ropes[a].asleep() {
                ropes[a].still = 0.0;
            }
        }
    }

    fn gather(&mut self, ropes: &mut [Rope]) {
        self.slivers.clear();
        self.places.clear();
        if ropes.iter().all(Rope::asleep) {
            return;
        }
        for rope in &mut *ropes {
            rope.sense();
        }
        let most = nodes(ropes);
        self.slivers.reserve_exact(most);
        self.places.reserve_exact(most);
        for (index, rope) in ropes.iter().enumerate() {
            let near = |other: &Rope| {
                let reach = rope.reach + other.reach + rope.desc.radius + other.desc.radius;
                !other.asleep() && rope.middle.distance(other.middle) < reach * 1.5 + NEAR
            };
            if rope.asleep() && !ropes.iter().any(near) {
                continue;
            }
            let skips = APART * rope.desc.radius / rope.chain.piece();
            let skips = (skips.max(1.0).ceil() as u16).saturating_add(1);
            let pairs = rope.chain.nodes.windows(2).zip(rope.chain.joined());
            for (piece, (pair, _)) in pairs.enumerate().filter(|(_, (_, joined))| **joined) {
                let thick = Vec3::splat(rope.desc.radius * 1.5 + NEAR);
                let next = [0, 1].map(|end| pair[end].place + pair[end].velocity * STEP);
                let low = pair[0].place.min(pair[1].place).min(next[0].min(next[1])) - thick;
                let high = pair[0].place.max(pair[1].place).max(next[0].max(next[1])) + thick;
                self.slivers.push(Sliver {
                    low: low.x,
                    high: high.x,
                    order: self.places.len() as u32,
                    asleep: rope.asleep(),
                    least: vec4(low.y, low.z, -high.y, -high.z),
                    most: vec4(high.y, high.z, -low.y, -low.z),
                });
                self.places.push(Place {
                    rope: index as u32,
                    piece: piece as u16,
                    skips,
                });
            }
        }
    }

    fn sweep(&mut self, ropes: &[Rope]) {
        self.list.sort_unstable_by_key(|crossing| crossing.pair);
        std::mem::swap(&mut self.list, &mut self.known);
        self.list.clear();
        let asleep = |pair: &Pair| pair.ropes.iter().all(|rope| ropes[*rope as usize].asleep());
        self.list
            .extend(self.known.iter().filter(|crossing| asleep(&crossing.pair)));
        self.slivers.sort_unstable_by(|a, b| a.low.total_cmp(&b.low));
        self.close.clear();
        for (index, one) in self.slivers.iter().enumerate() {
            let rest = self.slivers[index + 1..].iter();
            for other in rest.take_while(|other| other.low <= one.high) {
                if !one.least.cmple(other.most).all() || one.asleep && other.asleep {
                    continue;
                }
                let [a, b] = [one.order.min(other.order), one.order.max(other.order)];
                let [near, far] = [a, b].map(|order| self.places[order as usize]);
                if near.rope != far.rope || far.piece - near.piece >= near.skips {
                    self.close.push(u64::from(a) << 32 | u64::from(b));
                }
            }
        }
        self.close.sort_unstable();
        let room = MOST.saturating_sub(self.list.len());
        let mut at = 0;
        for close in self.close.iter().take(room) {
            let [a, b] = [close >> 32, close & 0xffff_ffff].map(|order| self.places[order as usize]);
            let pair = Pair {
                ropes: [a.rope, b.rope],
                pieces: [a.piece, b.piece],
            };
            let known = joins(&self.known, &mut at, pair);
            self.list.extend(known.or_else(|| fresh(ropes, pair)));
        }
    }

    fn of(&self, group: u32) -> std::ops::Range<usize> {
        let from = self.list.partition_point(|crossing| crossing.group < group);
        let to = self.list.partition_point(|crossing| crossing.group <= group);
        from..to
    }

    pub fn meets(&self, group: u32) -> bool {
        !self.of(group).is_empty()
    }

    pub fn part(&mut self, group: &[(u32, u32)], ropes: &mut [Rope], delta: f32) {
        let range = self.of(group[0].0);
        if range.is_empty() {
            return;
        }
        for rope in group.iter().map(|(_, rope)| *rope as usize) {
            if !ropes[rope].asleep() {
                self.travels.follow(rope, &ropes[rope].chain.nodes);
            }
        }
        for crossing in &mut self.list[range] {
            crossing.wanted = crossing.thick.min(crossing.wanted + LEAVES * delta);
            crossing.part(ropes, &mut self.travels);
        }
    }
}

fn tips(rope: &Rope, piece: usize) -> [f32; 2] {
    let joined = rope.chain.joined();
    let goes_on = |other: usize| joined.get(other).is_some_and(|joined| *joined);
    let low = if piece > 0 && goes_on(piece - 1) {
        0.0
    } else {
        0.001
    };
    let high = if goes_on(piece + 1) { 1.0 } else { 0.999 };
    [low, high]
}

fn fresh(ropes: &[Rope], pair: Pair) -> Option<Crossing> {
    let [a, b] = pair.ropes.map(|rope| &ropes[rope as usize]);
    if a.asleep() && b.asleep() {
        return None;
    }
    let meeting = pair.meet(ropes);
    (meeting.long > 1e-6).then(|| Crossing {
        pair,
        group: 0,
        thick: a.desc.radius + b.desc.radius,
        grip: (a.desc.friction * b.desc.friction).sqrt(),
        normal: meeting.away / meeting.long,
        tips: [0, 1].map(|side| tips([a, b][side], pair.pieces[side] as usize)),
        wanted: meeting.long.min(a.desc.radius + b.desc.radius),
        push: 0.0,
        nodes: [0; 2],
        until: f32::NEG_INFINITY,
    })
}
