use crate::crowd::{Aim, Crowd, Obstacle, State, Walker};
use crate::crush::BLOCKED_AFTER;
use crate::crush::Touch;
use crate::field::Field;
use crate::mesh::{Mesh, Spot, flat};
use crate::path::Turn;
use thrust_core::math::{Vec2, Vec3};

const TOUCH: f32 = 0.08;
const PROBE: f32 = 0.1;
const PATIENCE: f32 = 4.0;
const WEDGED: f32 = 2.0;
const PROGRESS: f32 = 0.1;
const AHEAD: f32 = 0.3;
const EASE: f32 = 20.0;
const PASSES: usize = 3;
const STAGGER: usize = 4;

fn upright(way: Vec2) -> Vec3 {
    Vec3::new(way.x, 0.0, way.y)
}

impl Crowd {
    pub fn step(&mut self, mesh: &Mesh, fields: &[Field], obstacles: &[Obstacle], delta: f32) {
        if delta <= 0.0 {
            return;
        }
        self.frame = self.frame.wrapping_add(1);
        let changed = self.version != mesh.version();
        self.version = mesh.version();
        for slot in 0..self.walkers.len() {
            let walker = &mut self.walkers[slot];
            if !walker.used {
                continue;
            }
            walker.stand(mesh);
            let look = (self.frame + slot).is_multiple_of(STAGGER);
            let again = walker.follow(mesh, fields, look, delta);
            if walker.aim == Aim::Way && (again || changed) {
                self.ask(slot as u32);
            }
        }
        self.find_ways(mesh);
        self.crowded.fill(&self.walkers, obstacles);
        for slot in 0..self.walkers.len() {
            if self.walkers[slot].used {
                let (wish, touched, swerve, front) =
                    self.crowded.avoid(&self.walkers, obstacles, slot, delta);
                let walker = &mut self.walkers[slot];
                (walker.next, walker.swerve, walker.front) = (wish, swerve, front);
                match touched {
                    Some(Touch::Join) => {
                        self.walkers[slot].state = State::Arrived;
                        self.walkers[slot].count = 0;
                    }
                    Some(Touch::Trade(other)) => self.trade(slot, other as usize),
                    None => {}
                }
            }
        }
        for _ in 0..PASSES {
            self.crowded.part(&mut self.walkers);
            for walker in self.walkers.iter_mut().filter(|walker| walker.used) {
                walker.next = walker.held(mesh, walker.next, delta);
            }
        }
        self.crowded.halt(&mut self.walkers);
        for walker in &mut self.walkers {
            let most = walker.gait.acceleration * delta * 2.0;
            let share = 1.0 - (-delta * EASE).exp();
            walker.wish += ((walker.next - walker.wish) * share).clamp_length_max(most);
        }
    }

    pub fn glide(&mut self, mesh: &Mesh, delta: f32) {
        for slot in 0..self.walkers.len() {
            let walker = &mut self.walkers[slot];
            if !walker.used {
                continue;
            }
            if let State::Jumping { to, .. } = walker.state {
                let way = to - walker.place;
                let most = walker.gait.speed * delta;
                if way.length() > most {
                    walker.place += way.normalize_or_zero() * most;
                    walker.velocity = flat(way).normalize_or_zero() * walker.gait.speed;
                } else {
                    let id = self.id(slot);
                    self.land(id, to);
                }
                continue;
            }
            if walker.outside {
                walker.place += upright(walker.wish) * delta;
                walker.velocity = walker.wish;
                continue;
            }
            let target = walker.spot.place + upright(walker.wish) * delta;
            walker.spot = mesh.slide(&walker.spot, target, &walker.gait.costs);
            walker.velocity = (flat(walker.spot.place) - flat(walker.place)) / delta;
            walker.place = walker.spot.place;
        }
    }
}

impl Crowd {
    fn trade(&mut self, slot: usize, other: usize) {
        let [me, you] = [self.walkers[slot], self.walkers[other]];
        let ahead = &mut self.walkers[other];
        (ahead.goal, ahead.turns, ahead.count) = (me.goal, me.turns, me.count);
        (ahead.whole, ahead.reaches, ahead.left) = (me.whole, me.reaches, me.left);
        (ahead.tail, ahead.best, ahead.depth) = (me.tail, me.left, me.depth);
        (ahead.state, ahead.waited) = (State::Walking, 0.0);
        let behind = &mut self.walkers[slot];
        (behind.goal, behind.depth) = (you.goal, you.depth);
        (behind.tail, behind.best) = (0.0, f32::INFINITY);
        behind.turns[0] = Turn {
            spot: Spot {
                place: you.goal,
                ..you.spot
            },
            leap: None,
        };
        (behind.count, behind.whole, behind.reaches, behind.waited) = (1, true, true, 0.0);
        for index in [slot, other] {
            self.walkers[index].trades += 1;
            self.walkers[index].stalls = 0;
        }
        if me.queued || !me.whole {
            self.ask(other as u32);
        }
    }
}

impl Walker {
    fn stand(&mut self, mesh: &Mesh) {
        if self.place == self.spot.place && mesh.holds(self.spot.poly) {
            self.outside = false;
            return;
        }
        let shape = mesh.shape();
        let near = |place: Vec3| flat(place).distance_squared(flat(self.place));
        let slid = mesh.slide(&self.spot, self.place, &self.gait.costs);
        let level = (slid.place.y - self.place.y).abs() < shape.height;
        if mesh.holds(slid.poly) && level && near(slid.place) < shape.cell * shape.cell * 0.25 {
            self.spot = slid;
            self.outside = false;
            return;
        }
        let wide = shape.radius * 2.0 + shape.cell;
        let found = mesh.nearest(self.place, Vec3::new(wide, shape.height, wide));
        let far = found.is_none_or(|found| near(found.place) > shape.cell * shape.cell * 0.25);
        self.outside = far;
        if let Some(found) = found {
            self.spot = found;
        }
    }

    pub fn leads(&self, other: &Self, earlier: bool) -> bool {
        if !matches!(self.aim, Aim::Flow(_)) || self.aim != other.aim {
            let way = (flat(other.place) - flat(self.place)).normalize_or_zero();
            let forward = self.prefer.normalize_or_zero() + other.prefer.normalize_or_zero();
            let score = way.dot(forward);
            if score.abs() > AHEAD {
                return score < 0.0;
            }
        }
        let (mine, theirs) = (self.left - self.depth, other.left - other.depth);
        mine < theirs || (mine == theirs && earlier)
    }

    pub fn ahead(&self, mut reach: f32) -> Vec2 {
        let mut here = flat(self.place);
        for turn in &self.turns[..self.count] {
            let next = flat(turn.spot.place);
            let away = here.distance(next);
            if away >= reach {
                here = here.lerp(next, reach / away);
                break;
            }
            (here, reach) = (next, reach - away);
        }
        (here - flat(self.place)).normalize_or_zero()
    }

    pub fn trading(&self) -> f32 {
        if self.waited > WEDGED { 0.5 } else { 0.25 }
    }

    fn sees(&self, mesh: &Mesh, to: Vec3) -> bool {
        let trace = mesh.trace(&self.spot, to, &self.gait.costs);
        trace.free && (trace.spot.place.y - to.y).abs() < mesh.shape().step * 2.0
    }

    fn follow(&mut self, mesh: &Mesh, fields: &[Field], look: bool, delta: f32) -> bool {
        self.prefer = Vec2::ZERO;
        if self.outside {
            let way = flat(self.spot.place) - flat(self.place);
            self.prefer = way.normalize_or_zero() * self.gait.speed.min(way.length() / delta);
            return false;
        }
        if let Aim::Flow(field) = self.aim {
            self.drift(mesh, fields.get(field), look || self.count == 0);
        }
        if self.state != State::Walking {
            return false;
        }
        let here = flat(self.place);
        let mut again = false;
        while self.count > 0 {
            let (turn, last) = (self.turns[0], self.count == 1);
            let way = flat(turn.spot.place) - here;
            let away = way.length();
            let ends = last && self.whole;
            if let Some(leap) = turn.leap.filter(|_| away < mesh.shape().cell * 2.0) {
                self.state = State::Jumping {
                    to: leap.to.place,
                    kind: leap.kind,
                };
                return false;
            }
            let room = match self.waited {
                waited if waited > WEDGED => self.gait.radius * 2.0,
                waited if waited > BLOCKED_AFTER => self.gait.radius,
                _ => TOUCH,
            };
            let near = away < room.max(TOUCH);
            if ends && turn.leap.is_none() && near {
                self.count = 0;
                self.state = if self.reaches {
                    State::Arrived
                } else {
                    State::Nearest
                };
                return false;
            }
            let next = self.turns[1].spot.place;
            let passes = !last && turn.leap.is_none();
            let near = away < TOUCH.max(self.gait.speed * delta * 1.5);
            if passes && (away < 0.01 || ((look || near) && self.sees(mesh, next))) {
                self.pass();
                continue;
            }
            if last && !self.whole && self.aim == Aim::Way {
                again |= look;
            }
            let rest = self.turns[..self.count].windows(2);
            let beyond = rest
                .map(|pair| pair[0].spot.place.distance(pair[1].spot.place))
                .sum::<f32>();
            if self.aim == Aim::Way {
                self.left = away + beyond + self.tail;
            }
            let braked = if ends && turn.leap.is_none() {
                (self.gait.acceleration * away).sqrt().min(away / (delta * 2.0))
            } else {
                f32::INFINITY
            };
            let speed = self.gait.speed.min(braked);
            self.prefer = way.normalize_or_zero() * speed;
            if self.left < self.best - PROGRESS {
                if self.best.is_finite() {
                    self.stalls = 0;
                }
                (self.best, self.waited) = (self.left, 0.0);
            } else {
                self.waited += delta;
            }
            if self.waited > PATIENCE {
                (self.waited, self.best) = (0.0, self.left);
                self.stalls += 1;
                again = true;
            }
            if look && !self.sees(mesh, turn.spot.place) {
                again = true;
            }
            break;
        }
        again && self.aim == Aim::Way
    }

    fn drift(&mut self, mesh: &Mesh, field: Option<&Field>, look: bool) {
        if matches!(self.state, State::Jumping { .. }) || !look {
            return;
        }
        let heading = field.and_then(|field| field.heading(mesh, &self.spot));
        let (Some(heading), Some(goal)) = (heading, field.and_then(Field::goal)) else {
            if self.count == 0 && field.is_none_or(|field| !field.stale(mesh)) {
                self.state = State::Lost;
            }
            return;
        };
        let leap = heading.leap.and_then(|(to, kind)| {
            let to = mesh.nearest(to, Vec3::ONE)?;
            Some(crate::path::Leap { to, kind })
        });
        let moved = self.goal.distance_squared(goal) > 0.25;
        if self.state == State::Arrived && !moved {
            return;
        }
        self.goal = goal;
        self.turns[0].spot.place = heading.place;
        self.turns[0].leap = leap;
        self.count = 1;
        (self.whole, self.reaches) = (heading.last, true);
        self.left = heading.left;
        self.state = State::Walking;
    }

    fn held(&self, mesh: &Mesh, wish: Vec2, delta: f32) -> Vec2 {
        if self.outside || wish == Vec2::ZERO {
            return wish;
        }
        let time = PROBE.max(delta);
        let target = self.spot.place + upright(wish) * time;
        let end = mesh.slide(&self.spot, target, &self.gait.costs);
        (flat(end.place) - flat(self.spot.place)) / time
    }
}
