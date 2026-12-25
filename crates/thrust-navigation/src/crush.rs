use crate::avoid::{Line, MOST_LINES, Meeting, solve};
use crate::crowd::{Contact, Crowded, Obstacle, State, Walker};
use crate::mesh::flat;
use thrust_core::math::Vec2;

const HORIZON: f32 = 1.2;
const FARTHEST: f32 = 3.5;
const DODGE: f32 = 0.12;
pub(crate) const BLOCKED_AFTER: f32 = 0.3;
const LOOK: f32 = 1.2;
const STUCK: f32 = 0.4;
const RETREAT: f32 = 0.5;
const TIED: f32 = 1.0;
const DEEP: f32 = 0.05;
const YIELDING: f32 = 0.85;
const CONTACT: f32 = 0.3;
const SOFT: f32 = 0.1;
const QUEUE: f32 = 0.5;
const MOST_TRADES: u32 = 8;
const MOST_STALLS: u32 = 3;
const ROUNDS: usize = 4;
const CROWDING: f32 = 1.3;
const OBSTACLE: u32 = 1 << 31;

pub(crate) enum Touch {
    Join,
    Trade(u32),
}

impl Crowded {
    pub fn fill(&mut self, walkers: &[Walker], obstacles: &[Obstacle]) {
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

    pub fn avoid(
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
                if settled && touched.is_none() && gap < me.trading() && me.waited > BLOCKED_AFTER {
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
                        touched = if me.stalls >= MOST_STALLS {
                            Some(Touch::Join)
                        } else {
                            nearer.then_some(if me.trades < MOST_TRADES {
                                Touch::Trade(*owner)
                            } else {
                                Touch::Join
                            })
                        };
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

    pub fn part(&mut self, walkers: &mut [Walker]) {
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

    pub fn halt(&mut self, walkers: &mut [Walker]) {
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
