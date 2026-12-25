use crate::avoid::MOST_LINES;
use crate::mesh::{Mesh, Spot, flat};
use crate::path::{Path, Turn};
use crate::search::{Progress, Search};
use crate::shape::Costs;
use std::collections::VecDeque;
use thrust_core::math::{Vec2, Vec3};
use thrust_core::world::Shift;
use thrust_spatial::SpatialHash;

pub(crate) const KEPT: usize = 6;
pub(crate) const CELL: f32 = 2.0;
const TURNS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WalkerId {
    slot: u32,
    age: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gait {
    pub radius: f32,
    pub speed: f32,
    pub acceleration: f32,
    pub costs: Costs,
}

impl Default for Gait {
    fn default() -> Self {
        Self {
            radius: 0.3,
            speed: 1.4,
            acceleration: 8.0,
            costs: Costs::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Obstacle {
    pub place: Vec3,
    pub velocity: Vec3,
    pub radius: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Standing,
    Searching,
    Walking,
    Jumping { to: Vec3, kind: u32 },
    Arrived,
    Nearest,
    Lost,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Aim {
    None,
    Way,
    Flow(usize),
}

#[derive(Clone, Copy)]
pub(crate) struct Walker {
    age: u32,
    pub used: bool,
    pub gait: Gait,
    pub spot: Spot,
    pub place: Vec3,
    pub velocity: Vec2,
    pub wish: Vec2,
    pub next: Vec2,
    pub prefer: Vec2,
    pub aim: Aim,
    pub goal: Vec3,
    pub group: u32,
    pub turns: [Turn; KEPT],
    pub count: usize,
    pub whole: bool,
    pub reaches: bool,
    pub queued: bool,
    pub outside: bool,
    pub front: bool,
    pub swerve: f32,
    pub left: f32,
    pub tail: f32,
    pub best: f32,
    pub depth: f32,
    pub waited: f32,
    pub stalls: u32,
    pub trades: u32,
    pub state: State,
}

#[derive(Clone, Copy)]
pub(crate) struct Contact {
    pub me: u32,
    pub other: u32,
    pub way: Vec2,
    pub most: f32,
    pub share: f32,
}

pub(crate) struct Crowded {
    pub contacts: Vec<Contact>,
    pub hash: SpatialHash,
    pub places: Vec<Vec3>,
    pub owners: Vec<u32>,
    pub widest: f32,
}

pub struct Crowd {
    pub budget: usize,
    pub(crate) walkers: Vec<Walker>,
    pub(crate) crowded: Crowded,
    free: Vec<u32>,
    most: usize,
    search: Search,
    path: Path,
    queue: VecDeque<u32>,
    active: Option<u32>,
    pub(crate) version: u32,
    pub(crate) frame: usize,
    slots: Vec<Vec3>,
    group: Vec<(f32, u32)>,
    groups: u32,
}

impl Crowd {
    pub fn new(most_walkers: usize, most_nodes: usize) -> Self {
        Self {
            budget: 512,
            walkers: Vec::with_capacity(most_walkers),
            crowded: Crowded {
                contacts: Vec::with_capacity(most_walkers * MOST_LINES),
                hash: SpatialHash::new(CELL),
                places: Vec::with_capacity(most_walkers),
                owners: Vec::with_capacity(most_walkers),
                widest: 0.0,
            },
            free: Vec::with_capacity(most_walkers),
            most: most_walkers,
            search: Search::new(most_nodes),
            path: Path::new(TURNS),
            queue: VecDeque::with_capacity(most_walkers),
            active: None,
            version: 0,
            frame: 0,
            slots: Vec::with_capacity(most_walkers),
            group: Vec::with_capacity(most_walkers),
            groups: 0,
        }
    }

    pub fn memory(&self) -> usize {
        self.walkers.capacity() * size_of::<Walker>()
            + self.search.memory()
            + self.most * (size_of::<Vec3>() * 2 + 40 + MOST_LINES * size_of::<Contact>())
            + TURNS * size_of::<Turn>()
    }

    pub fn len(&self) -> usize {
        self.walkers.len() - self.free.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn add(&mut self, spot: Spot, gait: Gait) -> Option<WalkerId> {
        let mut walker = Walker {
            age: 0,
            used: true,
            gait,
            spot,
            place: spot.place,
            velocity: Vec2::ZERO,
            wish: Vec2::ZERO,
            next: Vec2::ZERO,
            prefer: Vec2::ZERO,
            aim: Aim::None,
            goal: spot.place,
            group: 0,
            turns: [Turn { spot, leap: None }; KEPT],
            count: 0,
            whole: false,
            reaches: false,
            queued: false,
            outside: false,
            front: true,
            swerve: 0.0,
            left: 0.0,
            tail: 0.0,
            best: f32::INFINITY,
            depth: 0.0,
            waited: 0.0,
            stalls: 0,
            trades: 0,
            state: State::Standing,
        };
        if let Some(slot) = self.free.pop() {
            let old = &mut self.walkers[slot as usize];
            (walker.age, walker.queued) = (old.age, old.queued);
            *old = walker;
            return Some(WalkerId {
                slot,
                age: walker.age,
            });
        }
        if self.walkers.len() >= self.most {
            return None;
        }
        self.walkers.push(walker);
        Some(WalkerId {
            slot: self.walkers.len() as u32 - 1,
            age: 0,
        })
    }

    pub fn remove(&mut self, id: WalkerId) -> bool {
        let Some(walker) = self.walker_mut(id) else {
            return false;
        };
        walker.used = false;
        walker.age += 1;
        self.free.push(id.slot);
        true
    }

    pub(crate) fn id(&self, slot: usize) -> WalkerId {
        WalkerId {
            slot: slot as u32,
            age: self.walkers[slot].age,
        }
    }

    pub(crate) fn walker(&self, id: WalkerId) -> Option<&Walker> {
        let walker = self.walkers.get(id.slot as usize)?;
        (walker.used && walker.age == id.age).then_some(walker)
    }

    fn walker_mut(&mut self, id: WalkerId) -> Option<&mut Walker> {
        let walker = self.walkers.get_mut(id.slot as usize)?;
        (walker.used && walker.age == id.age).then_some(walker)
    }

    pub fn put(&mut self, id: WalkerId, place: Vec3, velocity: Vec3) {
        if let Some(walker) = self.walker_mut(id) {
            walker.place = place;
            walker.velocity = flat(velocity);
        }
    }

    pub fn set_gait(&mut self, id: WalkerId, gait: Gait) {
        if let Some(walker) = self.walker_mut(id) {
            walker.gait = gait;
        }
    }

    pub fn wish(&self, id: WalkerId) -> Vec3 {
        let wish = self.walker(id).map_or(Vec2::ZERO, |walker| walker.wish);
        Vec3::new(wish.x, 0.0, wish.y)
    }

    pub fn place(&self, id: WalkerId) -> Option<Vec3> {
        self.walker(id).map(|walker| walker.place)
    }

    pub fn spot(&self, id: WalkerId) -> Option<Spot> {
        self.walker(id).map(|walker| walker.spot)
    }

    pub fn state(&self, id: WalkerId) -> State {
        self.walker(id).map_or(State::Lost, |walker| walker.state)
    }

    pub fn waited(&self, id: WalkerId) -> f32 {
        self.walker(id).map_or(0.0, |walker| walker.waited)
    }

    pub fn turns(&self, id: WalkerId) -> &[Turn] {
        self.walker(id)
            .map_or(&[], |walker| &walker.turns[..walker.count])
    }

    pub fn go(&mut self, id: WalkerId, goal: Vec3) {
        let Some(walker) = self.walker_mut(id) else {
            return;
        };
        let moves = matches!(walker.state, State::Walking | State::Jumping { .. });
        if !moves {
            (walker.state, walker.count, walker.waited) = (State::Searching, 0, 0.0);
        }
        (walker.aim, walker.goal, walker.group) = (Aim::Way, goal, 0);
        (walker.depth, walker.best) = (0.0, f32::INFINITY);
        (walker.trades, walker.stalls) = (0, 0);
        self.ask(id.slot);
    }

    pub fn flow(&mut self, id: WalkerId, field: usize) {
        if let Some(walker) = self.walker_mut(id) {
            if walker.aim != Aim::Flow(field) {
                (walker.count, walker.waited, walker.best) = (0, 0.0, f32::INFINITY);
                walker.state = State::Searching;
            }
            walker.aim = Aim::Flow(field);
        }
    }

    pub fn stop(&mut self, id: WalkerId) {
        if let Some(walker) = self.walker_mut(id) {
            (walker.aim, walker.count, walker.left) = (Aim::None, 0, 0.0);
            walker.state = State::Standing;
        }
    }

    pub fn land(&mut self, id: WalkerId, place: Vec3) {
        let Some(walker) = self.walker_mut(id) else {
            return;
        };
        if let State::Jumping { .. } = walker.state {
            if let Some(leap) = walker.turns[0].leap.filter(|_| walker.count > 0) {
                walker.spot = leap.to;
            }
            walker.pass();
            walker.place = place;
            walker.state = State::Walking;
        }
    }

    pub fn gather(&mut self, mesh: &Mesh, walkers: &[WalkerId], goal: Spot) {
        self.slots.clear();
        self.group.clear();
        let mut middle = Vec2::ZERO;
        let mut widest = 0.0f32;
        for id in walkers {
            if let Some(walker) = self.walker(*id) {
                middle += flat(walker.place);
                widest = widest.max(walker.gait.radius);
                let away = walker.place.distance(goal.place);
                self.group.push((away, id.slot));
            }
        }
        let count = self.group.len();
        if count == 0 {
            return;
        }
        let ahead = (flat(goal.place) - middle / count as f32).normalize_or(Vec2::X);
        let room = widest * 2.0 + 0.25;
        let costs = Costs::default();
        for index in 0..count * 4 + 32 {
            if self.slots.len() == count {
                break;
            }
            let away = (index as f32).sqrt() * room * 0.56;
            let way = Vec2::from_angle(index as f32 * 2.399_963) * away;
            let place = goal.place + Vec3::new(way.x, 0.0, way.y);
            let trace = mesh.trace(&goal, place, &costs);
            if trace.free {
                self.slots.push(trace.spot.place);
            }
        }
        self.slots.resize(count, goal.place);
        self.slots
            .sort_unstable_by(|a, b| flat(*b).dot(ahead).total_cmp(&flat(*a).dot(ahead)));
        self.group
            .sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        self.groups = self.groups.wrapping_add(1).max(1);
        for index in 0..count {
            let (slot, place) = (self.group[index].1, self.slots[index]);
            let age = self.walkers[slot as usize].age;
            self.go(WalkerId { slot, age }, place);
            let walker = &mut self.walkers[slot as usize];
            walker.group = self.groups;
            walker.depth = (flat(place) - flat(goal.place)).dot(ahead);
        }
    }

    pub fn shift(&mut self, shift: Shift) {
        let away = shift.meters();
        for walker in &mut self.walkers {
            walker.place -= away;
            walker.goal -= away;
            walker.spot.place -= away;
            walker.turns.iter_mut().for_each(|turn| turn.shift(away));
            if let State::Jumping { to, .. } = &mut walker.state {
                *to -= away;
            }
        }
        self.search.shift(shift);
    }

    pub(crate) fn ask(&mut self, slot: u32) {
        if self.active == Some(slot) {
            self.active = None;
        }
        let walker = &mut self.walkers[slot as usize];
        if !walker.queued {
            walker.queued = true;
            self.queue.push_back(slot);
        }
    }

    pub(crate) fn find_ways(&mut self, mesh: &Mesh) {
        let mut budget = self.budget;
        while budget > 0 {
            let slot = match self.active {
                Some(slot) => slot,
                None => {
                    let Some(slot) = self.queue.pop_front() else {
                        return;
                    };
                    let walker = &mut self.walkers[slot as usize];
                    walker.queued = false;
                    if !walker.used || walker.aim != Aim::Way {
                        continue;
                    }
                    budget -= 1;
                    let shape = mesh.shape();
                    let reach = Vec3::new(1.0, shape.height, 1.0);
                    let start = match walker.state {
                        State::Jumping { to, .. } => mesh.nearest(to, reach),
                        _ => Some(walker.spot).filter(|spot| mesh.holds(spot.poly)),
                    };
                    let (Some(from), Some(goal)) = (start, mesh.nearest(walker.goal, reach)) else {
                        walker.state = State::Lost;
                        walker.count = 0;
                        continue;
                    };
                    self.search.begin(mesh, from, goal, &walker.gait.costs);
                    self.active = Some(slot);
                    slot
                }
            };
            if self.search.run(mesh, &mut budget) == Progress::Running {
                return;
            }
            self.active = None;
            let done = self.search.finish(mesh, &mut self.path);
            let walker = &mut self.walkers[slot as usize];
            if walker.used && walker.aim == Aim::Way {
                walker.take(done.then_some(&self.path));
            }
        }
    }
}

impl Walker {
    pub fn pass(&mut self) {
        if self.count > 0 {
            self.turns.copy_within(1..self.count, 0);
            self.count -= 1;
        }
    }

    fn take(&mut self, path: Option<&Path>) {
        let Some(path) = path else {
            self.state = State::Lost;
            self.count = 0;
            return;
        };
        let jumping = matches!(self.state, State::Jumping { .. });
        let skipped = usize::from(jumping || path.turns()[0].leap.is_none());
        let turns = &path.turns()[skipped.min(path.turns().len() - 1)..];
        let first = usize::from(jumping);
        self.count = turns.len().min(KEPT - first) + first;
        self.turns[first..self.count].copy_from_slice(&turns[..self.count - first]);
        self.whole = self.count - first == turns.len();
        self.reaches = path.complete;
        self.left = path.length();
        let kept = self.turns[first..self.count].windows(2);
        let kept = kept
            .map(|pair| pair[0].spot.place.distance(pair[1].spot.place))
            .sum::<f32>();
        let start = self.turns[first].spot.place.distance(path.turns()[0].spot.place);
        self.tail = if self.whole {
            0.0
        } else {
            (self.left - kept - start).max(0.0)
        };
        self.best = f32::INFINITY;
        self.waited = 0.0;
        if !jumping {
            self.state = State::Walking;
        }
    }
}
