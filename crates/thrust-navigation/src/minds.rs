use crate::mesh::{Mesh, Spot, flat};
use crate::shape::Costs;
use thrust_core::math::{Vec2, Vec3};
use thrust_core::world::Shift;

const RAYS: usize = 16;
const GOLDEN: f32 = 2.399_963;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gaze {
    pub range: f32,
    pub half_angle: f32,
    pub near: f32,
}

impl Default for Gaze {
    fn default() -> Self {
        Self {
            range: 20.0,
            half_angle: 1.0,
            near: 1.5,
        }
    }
}

impl Gaze {
    pub fn sees(
        &self,
        eye: Vec3,
        ahead: Vec3,
        target: Vec3,
        free: &mut dyn FnMut(Vec3, Vec3) -> bool,
    ) -> bool {
        let way = target - eye;
        let away = way.length();
        let inside = away <= self.near || {
            let cosine = flat(way).normalize_or_zero().dot(flat(ahead).normalize_or_zero());
            away <= self.range && cosine >= self.half_angle.cos()
        };
        inside && free(eye, target)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Patrol {
    pub next: usize,
    pub rest: f32,
    pub back: bool,
}

impl Patrol {
    pub fn step(&mut self, posts: &[Vec3], arrived: bool, pause: f32, delta: f32) -> Option<Vec3> {
        if posts.is_empty() {
            return None;
        }
        let round = if self.back && posts.len() > 1 {
            2 * (posts.len() - 1)
        } else {
            posts.len()
        };
        self.next %= round;
        if arrived {
            self.rest += delta;
            if self.rest < pause {
                return None;
            }
            self.rest = 0.0;
            self.next = (self.next + 1) % round;
        }
        Some(posts[self.post(posts.len())])
    }

    fn post(&self, count: usize) -> usize {
        if self.next < count {
            self.next
        } else {
            2 * (count - 1) - self.next
        }
    }
}

pub fn follow(mesh: &Mesh, leader: &Spot, velocity: Vec3, seat: Vec2, costs: &Costs) -> Vec3 {
    let ahead = flat(velocity).normalize_or(Vec2::Y);
    let side = Vec2::new(-ahead.y, ahead.x);
    let way = side * seat.x - ahead * seat.y;
    let place = leader.place + Vec3::new(way.x, 0.0, way.y);
    mesh.slide(leader, place, costs).place
}

pub fn flee(mesh: &Mesh, from: &Spot, threat: Vec3, distance: f32, costs: &Costs) -> Vec3 {
    let away = (flat(from.place) - flat(threat)).normalize_or(Vec2::X);
    let mut best = (f32::NEG_INFINITY, from.place);
    for ray in 0..RAYS {
        let turn = ray.div_ceil(2) as f32 * std::f32::consts::TAU / RAYS as f32;
        let turn = if ray.is_multiple_of(2) { turn } else { -turn };
        let way = Vec2::from_angle(turn).rotate(away) * distance;
        let end = mesh
            .slide(from, from.place + Vec3::new(way.x, 0.0, way.y), costs)
            .place;
        let run = flat(end).distance(flat(from.place));
        let score = flat(end).distance(flat(threat)) + run * 0.25 - turn.abs() * 0.1;
        if score > best.0 {
            best = (score, end);
        }
    }
    best.1
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hunt {
    pub last: Vec3,
    pub velocity: Vec3,
    pub since: f32,
    pub looked: u32,
    pub patience: f32,
}

impl Hunt {
    pub fn new(target: Vec3, patience: f32) -> Self {
        Self {
            last: target,
            velocity: Vec3::ZERO,
            since: 0.0,
            looked: 0,
            patience,
        }
    }

    pub fn see(&mut self, target: Vec3, velocity: Vec3) {
        *self = Self {
            last: target,
            velocity,
            since: 0.0,
            looked: 0,
            patience: self.patience,
        };
    }

    pub fn step(&mut self, mesh: &Mesh, arrived: bool, costs: &Costs, delta: f32) -> Option<Vec3> {
        self.since += delta;
        if self.since > self.patience {
            return None;
        }
        if arrived {
            self.looked += 1;
        }
        let guess = self.last + self.velocity * (self.looked.min(1) as f32 * 1.5);
        if self.looked == 0 {
            return Some(guess);
        }
        let shape = mesh.shape();
        let reach = Vec3::new(1.0, shape.height, 1.0);
        let start = mesh.nearest(self.last, reach)?;
        let turn = self.velocity.z.atan2(self.velocity.x) + (self.looked - 1) as f32 * GOLDEN;
        let away = 2.0 + 1.5 * (self.looked - 1) as f32;
        let way = Vec2::from_angle(turn) * away.min(15.0);
        Some(
            mesh.slide(&start, guess + Vec3::new(way.x, 0.0, way.y), costs)
                .place,
        )
    }

    pub fn shift(&mut self, shift: Shift) {
        self.last -= shift.meters();
    }
}
