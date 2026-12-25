use super::Walls;
use thrust_core::math::Vec3;

pub const MOST_OPENINGS: usize = 32;
const BEYOND: f32 = 0.7;
const MARGIN: f32 = 0.05;
const NONE: usize = usize::MAX;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Opening {
    pub position: Vec3,
    pub open: f32,
}

#[derive(Clone, Copy)]
struct Step {
    length: f32,
    level: f32,
    bend: f32,
    before: Vec3,
    first: usize,
    second: usize,
}

#[derive(Clone, Copy)]
pub(super) struct Way {
    pub aim: Vec3,
    pub length: f32,
    pub level: f32,
    pub bend: f32,
}

pub(super) struct Paths {
    pub openings: Vec<Opening>,
    steps: [Step; MOST_OPENINGS],
    heard: u32,
    linked: [u32; MOST_OPENINGS],
    unknown: u32,
    next_heard: usize,
    next_pair: usize,
}

const FAR: Step = Step {
    length: f32::INFINITY,
    level: 0.0,
    bend: 0.0,
    before: Vec3::ZERO,
    first: NONE,
    second: NONE,
};

pub(super) fn clear(walls: &impl Walls, from: Vec3, to: Vec3, margin: f32) -> bool {
    let way = to - from;
    let length = way.length();
    let limit = length - margin.max(MARGIN);
    limit <= 0.0 || walls.ray(from, way / length, limit).is_none()
}

fn bend(from: Vec3, corner: Vec3, to: Vec3) -> f32 {
    let into = (corner - from).normalize_or_zero();
    let out = (to - corner).normalize_or_zero();
    if into == Vec3::ZERO || out == Vec3::ZERO {
        0.0
    } else {
        1.0 - into.dot(out)
    }
}

fn mark(bits: &mut u32, index: usize, set: bool) {
    *bits = *bits & !(1 << index) | u32::from(set) << index;
}

impl Paths {
    pub fn new() -> Self {
        Self {
            openings: Vec::with_capacity(MOST_OPENINGS),
            steps: [FAR; MOST_OPENINGS],
            heard: 0,
            linked: [0; MOST_OPENINGS],
            unknown: 0,
            next_heard: 0,
            next_pair: 0,
        }
    }

    pub fn set(&mut self, openings: &[Opening]) {
        let openings = &openings[..openings.len().min(MOST_OPENINGS)];
        self.openings.truncate(openings.len());
        for (index, opening) in openings.iter().enumerate() {
            match self.openings.get_mut(index) {
                Some(old) => {
                    if old.position != opening.position {
                        self.unknown |= 1 << index;
                    }
                    *old = *opening;
                }
                None => {
                    self.openings.push(*opening);
                    self.unknown |= 1 << index;
                }
            }
        }
    }

    pub fn shift(&mut self, by: Vec3) {
        for opening in &mut self.openings {
            opening.position -= by;
        }
    }

    pub fn look(&mut self, walls: &impl Walls, ear: Vec3, everything: bool) -> usize {
        let count = self.openings.len();
        if count == 0 {
            return 0;
        }
        let mut rays = 0;
        let place = |index: usize| self.openings[index].position;
        for index in 0..count {
            let fresh = self.unknown & 1 << index != 0;
            if everything || fresh || index == self.next_heard % count {
                rays += 1;
                mark(&mut self.heard, index, clear(walls, ear, place(index), 0.0));
            }
            for other in (0..count).filter(|_| fresh).filter(|other| *other != index) {
                rays += 1;
                let open = clear(walls, place(index), place(other), 0.0);
                mark(&mut self.linked[index], other, open);
                mark(&mut self.linked[other], index, open);
            }
        }
        self.unknown = 0;
        self.next_heard = (self.next_heard + 1) % count;
        self.next_pair = (self.next_pair + 1) % (count * count);
        let (a, b) = (self.next_pair / count, self.next_pair % count);
        if a < b {
            rays += 1;
            let open = clear(walls, place(a), place(b), 0.0);
            mark(&mut self.linked[a], b, open);
            mark(&mut self.linked[b], a, open);
        }
        rays
    }

    pub fn solve(&mut self, ear: Vec3) {
        let count = self.openings.len();
        for (index, opening) in self.openings.iter().enumerate() {
            self.steps[index] = FAR;
            if self.heard & 1 << index != 0 && opening.open > 0.0 {
                self.steps[index] = Step {
                    length: ear.distance(opening.position),
                    level: 1.0,
                    before: ear,
                    first: index,
                    ..FAR
                };
            }
        }
        let mut done = 0u32;
        for _ in 0..count {
            let left = (0..count).filter(|index| done & 1 << index == 0);
            let Some(near) = left.min_by(|a, b| self.steps[*a].length.total_cmp(&self.steps[*b].length))
            else {
                return;
            };
            let step = self.steps[near];
            if step.length == f32::INFINITY {
                return;
            }
            done |= 1 << near;
            let corner = self.openings[near];
            for other in (0..count).filter(|other| self.linked[near] & 1 << other != 0) {
                let next = self.openings[other];
                let length = step.length + corner.position.distance(next.position);
                if done & 1 << other != 0 || next.open <= 0.0 || length >= self.steps[other].length {
                    continue;
                }
                let turn = bend(step.before, corner.position, next.position);
                self.steps[other] = Step {
                    length,
                    level: step.level * passed(corner.open, turn),
                    bend: step.bend + turn,
                    before: corner.position,
                    first: step.first,
                    second: if step.second == NONE { other } else { step.second },
                };
            }
        }
    }

    pub fn best(&self, source: Vec3, seen: u32) -> Option<Way> {
        let mut best: Option<Way> = None;
        for (index, opening) in self.openings.iter().enumerate() {
            let step = self.steps[index];
            if seen & 1 << index == 0 || step.first == NONE {
                continue;
            }
            let length = step.length + opening.position.distance(source);
            let turn = bend(step.before, opening.position, source);
            let level = step.level * passed(opening.open, turn);
            if best.is_some_and(|best| level * best.length <= best.level * length) {
                continue;
            }
            let door = self.openings[step.first].position;
            let next = self
                .openings
                .get(step.second)
                .map_or(source, |next| next.position);
            best = Some(Way {
                aim: door + (next - door).clamp_length_max(BEYOND),
                length,
                level,
                bend: step.bend + turn,
            });
        }
        best
    }
}

fn passed(open: f32, turn: f32) -> f32 {
    open.clamp(0.0, 1.0).sqrt() / (1.0 + 2.0 * turn)
}
