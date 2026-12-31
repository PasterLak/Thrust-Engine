use crate::Touch;

const MOST: usize = 4;
const STILL: f32 = 10.0;
const HOLD: f32 = 0.45;
const AGAIN: f32 = 0.3;
const BESIDE: f32 = 40.0;
const FLUNG: f32 = 300.0;
const MEMORY: f32 = 0.04;
const CLOSEST: f32 = 20.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Gesture {
    Tap { place: [f32; 2], count: u32 },
    Hold { place: [f32; 2] },
    Swipe { start: [f32; 2], side: Side, speed: f32 },
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Drag {
    pub start: [f32; 2],
    pub place: [f32; 2],
    pub moved: [f32; 2],
    pub held: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pair {
    pub place: [f32; 2],
    pub moved: [f32; 2],
    pub zoom: f32,
    pub turn: f32,
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
enum Phase {
    #[default]
    Idle,
    Waiting,
    Held,
    Dragging {
        held: bool,
        flies: bool,
    },
    Pair(u64),
}

#[derive(Clone, Copy, Debug)]
struct Tap {
    place: [f32; 2],
    count: u32,
    age: f32,
}

#[derive(Default, Debug)]
struct Pace {
    sum: [f32; 2],
    weight: f32,
}

#[derive(Default, Debug)]
pub struct Gestures {
    phase: Phase,
    first: u64,
    start: [f32; 2],
    age: f32,
    pace: Pace,
    tap: Option<Tap>,
    found: [Option<Gesture>; MOST],
    drag: Option<Drag>,
    pair: Option<Pair>,
}

fn less([a, b]: [f32; 2], [x, y]: [f32; 2]) -> [f32; 2] {
    [a - x, b - y]
}

fn middle([a, b]: [f32; 2], [x, y]: [f32; 2]) -> [f32; 2] {
    [(a + x) * 0.5, (b + y) * 0.5]
}

fn points([a, b]: [f32; 2], [wide, tall]: [f32; 2]) -> [f32; 2] {
    [a * wide, b * tall]
}

fn length([a, b]: [f32; 2]) -> f32 {
    a.hypot(b)
}

fn side([a, b]: [f32; 2]) -> Side {
    match (a.abs() > b.abs(), a > 0.0, b > 0.0) {
        (true, true, _) => Side::Right,
        (true, false, _) => Side::Left,
        (false, _, true) => Side::Down,
        (false, _, false) => Side::Up,
    }
}

impl Pace {
    fn follow(&mut self, moved: [f32; 2], delta: f32) {
        let kept = (-delta / MEMORY).exp();
        for (sum, moved) in self.sum.iter_mut().zip(moved) {
            *sum = *sum * kept + moved / delta * (1.0 - kept);
        }
        self.weight = self.weight * kept + 1.0 - kept;
    }

    fn speed(&self) -> [f32; 2] {
        self.sum.map(|sum| sum / self.weight.max(1e-6))
    }
}

impl Gestures {
    pub fn update(&mut self, touches: impl IntoIterator<Item = Touch>, size: [f32; 2], delta: f32) {
        let delta = delta.max(1e-4);
        self.found = [None; MOST];
        (self.drag, self.pair) = (None, None);
        self.tap = self.tap.and_then(|tap| {
            let age = tap.age + delta;
            (age <= AGAIN || self.phase != Phase::Idle).then_some(Tap { age, ..tap })
        });
        let (mut first, mut second, mut third) = (None, None, None);
        let partner = match self.phase {
            Phase::Pair(id) => Some(id),
            _ => None,
        };
        for touch in touches {
            if self.phase == Phase::Idle && first.is_none() {
                self.begin(&touch);
            }
            if touch.id == self.first && first.is_none() {
                first = Some(touch);
            } else if Some(touch.id) == partner {
                second = Some(touch);
            } else if !touch.ended && third.is_none() {
                third = Some(touch);
            }
        }
        let second = if partner.is_some() { second } else { third };
        match (first, second) {
            (Some(first), Some(second)) => self.both(&first, &second, size),
            (Some(one), None) | (None, Some(one)) if partner.is_some() => self.part(&one),
            (Some(first), None) => self.one(&first, size, delta),
            (None, _) => self.phase = Phase::Idle,
        }
    }

    pub fn found(&self) -> impl Iterator<Item = Gesture> + '_ {
        self.found.iter().flatten().copied()
    }

    pub fn drag(&self) -> Option<Drag> {
        self.drag
    }

    pub fn pair(&self) -> Option<Pair> {
        self.pair
    }

    fn tell(&mut self, gesture: Gesture) {
        if let Some(place) = self.found.iter_mut().find(|place| place.is_none()) {
            *place = Some(gesture);
        }
    }

    fn begin(&mut self, touch: &Touch) {
        self.phase = Phase::Waiting;
        (self.first, self.start, self.age) = (touch.id, touch.start, 0.0);
        self.pace = Pace::default();
    }

    fn one(&mut self, touch: &Touch, size: [f32; 2], delta: f32) {
        self.age += delta;
        self.pace.follow(points(touch.moved, size), delta);
        let mut moved = touch.moved;
        let away = length(points(less(touch.place, self.start), size)) > STILL;
        if matches!(self.phase, Phase::Waiting | Phase::Held) && away {
            let held = self.phase == Phase::Held;
            self.phase = Phase::Dragging { held, flies: !held };
            moved = less(touch.place, self.start);
        }
        if self.phase == Phase::Waiting && self.age > HOLD {
            self.phase = Phase::Held;
            self.tell(Gesture::Hold { place: touch.place });
        }
        if let Phase::Dragging { held, .. } = self.phase {
            self.drag = Some(Drag {
                start: self.start,
                place: touch.place,
                moved,
                held,
            });
        }
        if touch.ended {
            self.lift(touch, size);
        }
    }

    fn lift(&mut self, touch: &Touch, size: [f32; 2]) {
        match self.phase {
            Phase::Waiting => {
                let near = |tap: &Tap| length(points(less(tap.place, touch.place), size)) <= BESIDE;
                let before = self.tap.filter(|tap| tap.age - self.age <= AGAIN && near(tap));
                let count = before.map_or(1, |tap| tap.count + 1);
                let place = touch.place;
                self.tell(Gesture::Tap { place, count });
                self.tap = Some(Tap {
                    place,
                    count,
                    age: 0.0,
                });
            }
            Phase::Dragging { flies: true, .. } => {
                let speed = self.pace.speed();
                if length(speed) >= FLUNG {
                    self.tell(Gesture::Swipe {
                        start: self.start,
                        side: side(speed),
                        speed: length(speed),
                    });
                }
            }
            _ => {}
        }
        self.phase = Phase::Idle;
    }

    fn both(&mut self, first: &Touch, second: &Touch, size: [f32; 2]) {
        let place = middle(first.place, second.place);
        let known = self.phase == Phase::Pair(second.id);
        let mut pair = Pair {
            place,
            moved: [0.0; 2],
            zoom: 1.0,
            turn: 0.0,
        };
        if known {
            let old = [first, second].map(|touch| less(touch.place, touch.moved));
            let before = points(less(old[1], old[0]), size);
            let now = points(less(second.place, first.place), size);
            pair.moved = less(place, middle(old[0], old[1]));
            pair.zoom = length(now).max(CLOSEST) / length(before).max(CLOSEST);
            if length(now).min(length(before)) >= CLOSEST {
                let cross = before[0] * now[1] - before[1] * now[0];
                let dot = before[0] * now[0] + before[1] * now[1];
                pair.turn = cross.atan2(dot);
            }
        }
        (self.pair, self.tap) = (Some(pair), None);
        self.phase = match (first.ended, second.ended) {
            (false, false) => Phase::Pair(second.id),
            (true, true) => Phase::Idle,
            (gone, _) => {
                self.stay(if gone { second } else { first });
                self.phase
            }
        };
    }

    fn part(&mut self, left: &Touch) {
        self.stay(left);
        if left.ended {
            self.phase = Phase::Idle;
        }
    }

    fn stay(&mut self, left: &Touch) {
        (self.first, self.start) = (left.id, left.place);
        self.phase = Phase::Dragging {
            held: false,
            flies: false,
        };
    }
}

#[cfg(test)]
mod tests;
