use crate::avoid::{Line, MOST_LINES, Meeting, solve};
use crate::crowd::{Aim, Contact, Crowd, Crowded, Obstacle, State, Walker};
use crate::field::Field;
use crate::mesh::{Mesh, Spot, flat};
use crate::path::Turn;
use thrust_core::math::{Vec2, Vec3};

const HORIZON: f32 = 1.2;
const FARTHEST: f32 = 3.5;
const TOUCH: f32 = 0.08;
const PROBE: f32 = 0.1;
const PATIENCE: f32 = 4.0;
const DODGE: f32 = 0.12;
const BLOCKED_AFTER: f32 = 0.3;
const PROGRESS: f32 = 0.1;
const AHEAD: f32 = 0.3;
const LOOK: f32 = 1.2;
const STUCK: f32 = 0.4;
const RETREAT: f32 = 0.5;
const TIED: f32 = 1.0;
const DEEP: f32 = 0.05;
const YIELDING: f32 = 0.85;
const CONTACT: f32 = 0.3;
const SOFT: f32 = 0.1;
const QUEUE: f32 = 0.5;
const EASE: f32 = 20.0;
const MOST_TRADES: u32 = 8;
const PASSES: usize = 3;
const ROUNDS: usize = 4;
const CROWDING: f32 = 1.3;
const STAGGER: usize = 4;
const OBSTACLE: u32 = 1 << 31;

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

enum Touch {
    Join,
    Trade(u32),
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

    fn leads(&self, other: &Self, earlier: bool) -> bool {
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

    fn ahead(&self, mut reach: f32) -> Vec2 {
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
            let near = away < TOUCH || (self.waited > BLOCKED_AFTER && away < self.gait.radius);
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
                (self.best, self.waited) = (self.left, 0.0);
            } else {
                self.waited += delta;
            }
            if self.waited > PATIENCE {
                (self.waited, self.best) = (0.0, self.left);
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

impl Crowded {
    fn fill(&mut self, walkers: &[Walker], obstacles: &[Obstacle]) {
        self.contacts.clear();
        self.places.clear();
        self.owners.clear();
        self.widest = 0.0;
        for (slot, walker) in walkers.iter().enumerate() {
            if walker.used && !matches!(walker.state, State::Jumping { .. }) {
                self.places.push(walker.place);
                self.owners.push(slot as u32);
                self.widest = self.widest.max(walker.gait.radius);
            }
        }
        for (slot, obstacle) in obstacles.iter().enumerate() {
            self.places.push(obstacle.place);
            self.owners.push(slot as u32 | OBSTACLE);
            self.widest = self.widest.max(obstacle.radius);
        }
        self.hash.rebuild(&self.places);
    }

    fn avoid(
        &mut self,
        walkers: &[Walker],
        obstacles: &[Obstacle],
        slot: usize,
        delta: f32,
    ) -> (Vec2, Option<Touch>, f32, bool) {
        let me = &walkers[slot];
        let most = me.gait.acceleration * delta;
        let eased = |wish: Vec2| me.wish + (wish - me.wish).clamp_length_max(most);
        if me.prefer == Vec2::ZERO && me.wish.length_squared() < 1e-4 {
            return (eased(Vec2::ZERO), None, 0.0, true);
        }
        let body = me.gait.radius;
        let reach =
            (body + self.widest + me.gait.speed * HORIZON).min(FARTHEST.max(body + self.widest + 1.0));
        let mut near = [(f32::INFINITY, 0u32); MOST_LINES];
        let mut count = 0;
        let here = flat(me.place);
        self.hash.query_radius(me.place, reach, |index| {
            let owner = self.owners[index as usize];
            if owner == slot as u32 {
                return;
            }
            let wide = match owner & OBSTACLE {
                0 => walkers[owner as usize].gait.radius,
                _ => obstacles[(owner ^ OBSTACLE) as usize].radius,
            };
            let entry = (flat(self.places[index as usize]).distance(here) - wide, owner);
            let less = |a: (f32, u32), b: (f32, u32)| a.0 < b.0 || (a.0 == b.0 && a.1 < b.1);
            if count == MOST_LINES && !less(entry, near[count - 1]) {
                return;
            }
            let mut at = count.min(MOST_LINES - 1);
            while at > 0 && less(entry, near[at - 1]) {
                near[at] = near[at - 1];
                at -= 1;
            }
            near[at] = entry;
            count = (count + 1).min(MOST_LINES);
        });
        let mut lines = [Line::default(); MOST_LINES];
        let mut used = 0;
        let mut touched = None;
        let mut strange = false;
        let (mut front, mut retreats) = (true, false);
        for (_, owner) in &near[..count] {
            let (place, velocity, radius, share, horizon) = if owner & OBSTACLE == 0 {
                let other = &walkers[*owner as usize];
                let same =
                    me.goal.distance_squared(other.goal) < 4.0 || (me.group != 0 && me.group == other.group);
                let gap = here.distance(flat(other.place)) - body - other.gait.radius;
                let settled = matches!(other.state, State::Arrived) && me.state == State::Walking;
                if settled && touched.is_none() && gap < 0.25 && me.waited > BLOCKED_AFTER {
                    let there = flat(me.goal);
                    if me.goal.distance_squared(other.goal) < 0.01 {
                        let patient = me.waited > BLOCKED_AFTER && me.left < other.left + body * 4.0;
                        let full = || {
                            let settled = |walker: &&Walker| {
                                walker.state == State::Arrived && walker.goal.distance_squared(me.goal) < 0.01
                            };
                            let count = walkers.iter().filter(settled).count();
                            body * (3.0 + CROWDING * (count as f32).sqrt())
                        };
                        touched = (patient && me.left < full()).then_some(Touch::Join);
                    } else if me.group != 0 && me.group == other.group {
                        let nearer = flat(other.place).distance(there) < here.distance(there);
                        touched = nearer.then_some(if me.trades < MOST_TRADES {
                            Touch::Trade(*owner)
                        } else {
                            Touch::Join
                        });
                    }
                }
                let rests = other.prefer == Vec2::ZERO;
                let ahead = me.leads(other, slot < *owner as usize);
                strange |= !same || rests;
                let share = match (rests, same) {
                    (true, _) => 1.0,
                    (_, false) if me.waited.min(other.waited) < TIED => 0.5,
                    (_, false) if slot < *owner as usize => 1.0 - YIELDING,
                    (_, false) => YIELDING,
                    _ if ahead => 1.0 - YIELDING,
                    _ => YIELDING,
                };
                if gap < CONTACT && (slot < *owner as usize || rests) {
                    let way = (flat(other.place) - here).normalize_or(Vec2::X);
                    self.contacts.push(Contact {
                        me: slot as u32,
                        other: if rests { slot as u32 } else { *owner },
                        way,
                        most: gap / SOFT,
                        share,
                    });
                }
                if same && !rests && !ahead && gap < CONTACT {
                    front = false;
                    let stuck = other.waited.min(me.waited) > STUCK;
                    retreats |= gap < 0.1 && other.front && stuck;
                }
                if same && !rests && ahead {
                    continue;
                }
                let horizon = if same && !rests { QUEUE } else { HORIZON };
                let share = if same { 1.0 } else { share };
                (other.place, other.velocity, other.gait.radius, share, horizon)
            } else {
                let other = &obstacles[(owner ^ OBSTACLE) as usize];
                strange = true;
                (other.place, flat(other.velocity), other.radius, 1.0, HORIZON)
            };
            if (place.y - me.place.y).abs() > 2.0 {
                continue;
            }
            let meeting = Meeting {
                way: flat(place) - here,
                closing: me.velocity - velocity,
                room: body + radius + 0.02,
                share,
            };
            lines[used] = meeting.line(me.velocity, horizon, delta.max(0.05));
            used += 1;
        }
        if retreats {
            return (eased(me.ahead(LOOK) * -RETREAT), touched, 0.0, front);
        }
        let plain = solve(&lines[..used], me.gait.speed, me.prefer);
        let blocked = strange && plain.distance_squared(me.prefer) > 0.01;
        let turn = if blocked {
            DODGE + (me.waited * 0.8).min(1.2)
        } else {
            0.0
        };
        let swerve = me.swerve + (turn - me.swerve).clamp(-delta * 2.0, delta * 2.0);
        let wish = if swerve > 0.01 {
            solve(
                &lines[..used],
                me.gait.speed,
                Vec2::from_angle(swerve).rotate(me.prefer),
            )
        } else {
            plain
        };
        (eased(wish), touched, swerve, front)
    }

    fn part(&mut self, walkers: &mut [Walker]) {
        for _ in 0..ROUNDS {
            for contact in &self.contacts {
                let Contact {
                    me,
                    other,
                    way,
                    most,
                    share,
                } = *contact;
                let alone = me == other;
                let speed = if alone {
                    Vec2::ZERO
                } else {
                    walkers[other as usize].next
                };
                let excess = (walkers[me as usize].next - speed).dot(way) - most;
                if excess > 0.0 {
                    walkers[me as usize].next -= way * excess * share;
                    if !alone {
                        walkers[other as usize].next += way * excess * (1.0 - share);
                    }
                }
            }
        }
    }

    fn halt(&mut self, walkers: &mut [Walker]) {
        for contact in &self.contacts {
            let Contact {
                me, other, way, most, ..
            } = *contact;
            let mine = walkers[me as usize].next.dot(way).max(0.0);
            let theirs = if me == other {
                0.0
            } else {
                (-walkers[other as usize].next.dot(way)).max(0.0)
            };
            let excess = mine + theirs - most.max(0.0);
            if most > -DEEP / SOFT {
                continue;
            }
            if excess > 0.0 {
                let share = excess / (mine + theirs);
                walkers[me as usize].next -= way * mine * share;
                if me != other {
                    walkers[other as usize].next += way * theirs * share;
                }
            }
        }
    }
}
