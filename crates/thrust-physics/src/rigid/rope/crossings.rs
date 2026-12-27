use super::Rope;
use super::echoes::Echoes;
use crate::rigid::STEP;
use crate::rigid::soft::solve::Node;
use thrust_core::math::Vec3;

const MOST: usize = 8192;
const NEAR: f32 = 0.005;
const APART: f32 = 4.0;
const LEAVES: f32 = 1.0;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Pair {
    ropes: [u32; 2],
    pieces: [u16; 2],
}

#[derive(Clone, Copy)]
struct Crossing {
    pair: Pair,
    group: u32,
    thick: f32,
    grip: f32,
    normal: Vec3,
    tips: [[f32; 2]; 2],
    wanted: f32,
    push: f32,
}

#[derive(Clone, Copy)]
struct Sliver {
    low: Vec3,
    high: Vec3,
    rope: u32,
    piece: u16,
}

#[derive(Clone)]
struct Meeting {
    shares: [f32; 2],
    away: Vec3,
    long: f32,
}

#[derive(Clone, Default)]
pub struct Crossings {
    pub on: bool,
    list: Vec<Crossing>,
    known: Vec<Crossing>,
    slivers: Vec<Sliver>,
    roots: Vec<u32>,
    pub order: Vec<(u32, u32)>,
    pub echoes: Echoes,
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

    fn part(&self, ropes: &mut [Rope], shares: [f32; 2], push: Vec3) {
        for (side, sign) in [(0, -1.0), (1, 1.0)] {
            let rope = &mut ropes[self.ropes[side] as usize];
            if rope.asleep() {
                continue;
            }
            let (piece, share) = (self.pieces[side] as usize, shares[side]);
            for (index, share) in [(piece, 1.0 - share), (piece + 1, share)] {
                let node = &mut rope.chain.nodes[index];
                node.place += push * (sign * share * node.lightness);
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

    fn part(&mut self, ropes: &mut [Rope]) {
        let meeting = self.pair.meet(ropes);
        let light = self.pair.lightness(ropes, meeting.shares);
        if light <= 0.0 {
            return;
        }
        self.push = ((self.wanted - self.look(&meeting)) / light).max(0.0);
        if self.push <= 0.0 {
            return;
        }
        self.pair.part(ropes, meeting.shares, self.normal * self.push);
        let slid = self.pair.gone(ropes, meeting.shares);
        let slid = slid - self.normal * slid.dot(self.normal);
        let drag = (slid / light).clamp_length_max(self.push * self.grip);
        self.pair.part(ropes, meeting.shares, -drag);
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
            for crossing in &self.list {
                let [a, b] = crossing.pair.ropes.map(|rope| root(&mut self.roots, rope));
                self.roots[a.max(b) as usize] = a.min(b);
            }
            for crossing in &mut self.list {
                crossing.group = root(&mut self.roots, crossing.pair.ropes[0]);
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
        if ropes.iter().all(Rope::asleep) {
            return;
        }
        for rope in &mut *ropes {
            rope.sense();
        }
        for (index, rope) in ropes.iter().enumerate() {
            let near = |other: &Rope| {
                let reach = rope.reach + other.reach + rope.desc.radius + other.desc.radius;
                !other.asleep() && rope.middle.distance(other.middle) < reach * 1.5 + NEAR
            };
            if rope.asleep() && !ropes.iter().any(near) {
                continue;
            }
            let pairs = rope.chain.nodes.windows(2).zip(rope.chain.joined());
            for (piece, (pair, _)) in pairs.enumerate().filter(|(_, (_, joined))| **joined) {
                let thick = Vec3::splat(rope.desc.radius * 1.5 + NEAR);
                let next = [0, 1].map(|end| pair[end].place + pair[end].velocity * STEP);
                self.slivers.push(Sliver {
                    low: pair[0].place.min(pair[1].place).min(next[0].min(next[1])) - thick,
                    high: pair[0].place.max(pair[1].place).max(next[0].max(next[1])) + thick,
                    rope: index as u32,
                    piece: piece as u16,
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
        self.slivers.sort_unstable_by(|a, b| a.low.x.total_cmp(&b.low.x));
        for (index, one) in self.slivers.iter().enumerate() {
            let rest = self.slivers[index + 1..].iter();
            for other in rest.take_while(|other| other.low.x <= one.high.x) {
                let apart = one.low.cmpgt(other.high) | one.high.cmplt(other.low);
                if apart.any() || self.list.len() >= MOST {
                    continue;
                }
                let (a, b) = if (one.rope, one.piece) < (other.rope, other.piece) {
                    (one, other)
                } else {
                    (other, one)
                };
                let pair = Pair {
                    ropes: [a.rope, b.rope],
                    pieces: [a.piece, b.piece],
                };
                let known = self.known.binary_search_by_key(&pair, |crossing| crossing.pair);
                let crossing = match known {
                    _ if asleep(&pair) => None,
                    Ok(place) => Some(self.known[place]),
                    Err(_) => fresh(ropes, pair),
                };
                self.list.extend(crossing);
            }
        }
    }

    fn of(&mut self, group: u32) -> &mut [Crossing] {
        let from = self.list.partition_point(|crossing| crossing.group < group);
        let to = self.list.partition_point(|crossing| crossing.group <= group);
        &mut self.list[from..to]
    }

    pub fn begin(&mut self, group: u32, delta: f32) {
        for crossing in self.of(group) {
            crossing.wanted = crossing.thick.min(crossing.wanted + LEAVES * delta);
        }
    }

    pub fn meets(&mut self, group: u32) -> bool {
        !self.of(group).is_empty()
    }

    pub fn part(&mut self, group: u32, ropes: &mut [Rope]) {
        for crossing in self.of(group) {
            crossing.part(ropes);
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
    if pair.ropes[0] == pair.ropes[1] {
        let between = f32::from(pair.pieces[1] - pair.pieces[0]) - 1.0;
        if between < 1.0 || between * a.chain.piece() < APART * a.desc.radius {
            return None;
        }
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
    })
}
