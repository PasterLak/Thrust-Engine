use super::{Body, Place, RigidBodies, Shape, pose, quiet, vector};
use rapier3d::prelude::{
    ColliderBuilder, ColliderHandle, RigidBodyBuilder, RigidBodyHandle, RigidBodyType, SharedShape,
};
use thrust_core::math::{Affine3A, Quat, Vec3};

const MOST_HITS: usize = 4;
const SLACK: f32 = 0.97;

#[derive(Clone)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct Piece {
    pub shape: Shape,
    pub center: Vec3,
    pub mass: f32,
    pub anchored: bool,
}

#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct Seam {
    pub pieces: [usize; 2],
    pub middle: Vec3,
    pub strength: f32,
}

#[derive(Clone, Copy, Debug)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct BreakDesc {
    pub rotation: Quat,
    pub position: Vec3,
    pub friction: f32,
    pub bounce: f32,
    pub drag: f32,
    pub buoyancy: f32,
    pub reach: f32,
}

#[derive(Clone)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub(super) struct Breakable {
    pieces: Vec<Piece>,
    seams: Vec<Seam>,
    colliders: Vec<ColliderHandle>,
    first: usize,
    leaders: Vec<usize>,
    told: Vec<Option<Place>>,
    reach: f32,
    weakest: f32,
}

#[derive(Clone, Copy)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
struct Hit {
    piece: usize,
    point: Vec3,
    impulse: Vec3,
    striker: Option<RigidBodyHandle>,
}

impl Piece {
    pub fn new(corners: &[Vec3], center: Vec3, mass: f32) -> Option<Self> {
        Some(Self {
            shape: Shape::hull(corners.iter().map(|corner| *corner * SLACK))?,
            center,
            mass,
            anchored: false,
        })
    }
}

impl Breakable {
    fn group(&self, leader: usize) -> impl Iterator<Item = usize> + '_ {
        (0..self.leaders.len()).filter(move |piece| self.leaders[*piece] == leader)
    }

    fn offset(&self, piece: usize) -> Vec3 {
        self.pieces[piece].center - self.pieces[self.leaders[piece]].center
    }

    fn weigh(&mut self) {
        let strengths = self.seams.iter().map(|seam| seam.strength);
        self.weakest = strengths.fold(f32::MAX, f32::min);
    }

    fn regroup(&self) -> Vec<usize> {
        let mut names: Vec<usize> = (0..self.pieces.len()).collect();
        loop {
            let mut changed = false;
            for seam in &self.seams {
                let [a, b] = seam.pieces;
                let low = names[a].min(names[b]);
                changed |= names[a] != low || names[b] != low;
                (names[a], names[b]) = (low, low);
            }
            if !changed {
                break;
            }
        }
        let mut leaders = vec![usize::MAX; self.pieces.len()];
        for (piece, name) in names.iter().enumerate() {
            let best = &mut leaders[*name];
            let leads = |piece: usize| (self.leaders[piece] == piece, self.pieces[piece].mass);
            if *best == usize::MAX || leads(piece) > leads(*best) {
                *best = piece;
            }
        }
        names.iter().map(|name| leaders[*name]).collect()
    }
}

fn nearness(place: Vec3, point: Vec3, reach: f32) -> f32 {
    (1.0 - place.distance(point) / reach.max(1e-3)).max(0.0)
}

impl RigidBodies {
    pub fn add_breakable(&mut self, pieces: &[Piece], seams: &[Seam], desc: &BreakDesc) -> usize {
        let first = self.bodies.len();
        let mut colliders = Vec::with_capacity(pieces.len());
        for piece in pieces {
            let place = (desc.rotation, desc.position + desc.rotation * piece.center);
            let body = RigidBodyBuilder::dynamic()
                .pose(pose(place.0, place.1))
                .linear_damping(desc.drag * 0.4)
                .angular_damping(desc.drag)
                .ccd_enabled(true)
                .enabled(false);
            let handle = self.world.bodies.insert(body);
            let collider = ColliderBuilder::new(piece.shape.shape.clone())
                .position(pose(Quat::IDENTITY, piece.shape.center))
                .mass(piece.mass)
                .friction(desc.friction)
                .restitution(desc.bounce);
            let world = &mut self.world;
            colliders.push(
                world
                    .colliders
                    .insert_with_parent(collider, handle, &mut world.bodies),
            );
            self.bodies.push(Body {
                handle,
                before: place,
                now: place,
                center: Vec3::ZERO,
                reach: piece.shape.reach + piece.shape.center.length(),
                buoyancy: desc.buoyancy,
                moving: false,
                shape: piece.shape.shape.clone(),
                held: None,
                calm: quiet::Calm::at(place),
                limp: false,
                asleep: false,
                swift: false,
                wet: false,
            });
        }
        let mut breakable = Breakable {
            seams: seams.to_vec(),
            colliders,
            first,
            leaders: (0..pieces.len()).collect(),
            told: vec![None; pieces.len()],
            reach: desc.reach,
            weakest: 0.0,
            pieces: pieces.to_vec(),
        };
        breakable.weigh();
        self.divide(&mut breakable, true);
        for body in &self.bodies[first..] {
            if let Some(state) = self.world.bodies.get_mut(body.handle) {
                state.sleep();
            }
        }
        self.breakables.push(breakable);
        self.changed = true;
        self.breakables.len() - 1
    }

    fn divide(&mut self, breakable: &mut Breakable, fresh: bool) {
        let leaders = breakable.regroup();
        let old = std::mem::replace(&mut breakable.leaders, leaders);
        for leader in 0..old.len() {
            if breakable.leaders[leader] != leader {
                self.switch(breakable.first + leader, false, false);
                continue;
            }
            let group: Vec<_> = breakable.group(leader).collect();
            let size = old.iter().filter(|other| **other == leader).count();
            if !fresh && old[leader] == leader && size == group.len() {
                continue;
            }
            let body = breakable.first + leader;
            let before = breakable.first + old[leader];
            if before != body {
                self.follow_on(
                    before,
                    body,
                    breakable.pieces[leader].center - breakable.pieces[old[leader]].center,
                );
            }
            let anchored = group.iter().any(|piece| breakable.pieces[*piece].anchored);
            self.switch(body, true, anchored);
            let handle = self.bodies[body].handle;
            let mut parts = Vec::with_capacity(group.len());
            let mut reach = 0.0f32;
            for piece in &group {
                let shape = &breakable.pieces[*piece].shape;
                let offset = breakable.offset(*piece) + shape.center;
                let local = pose(Quat::IDENTITY, offset);
                reach = reach.max(offset.length() + shape.reach);
                parts.push((local, shape.shape.clone()));
                if !fresh && old[*piece] == leader {
                    continue;
                }
                let world = &mut self.world;
                let collider = breakable.colliders[*piece];
                world
                    .colliders
                    .set_parent(collider, Some(handle), &mut world.bodies);
                if let Some(collider) = world.colliders.get_mut(collider) {
                    collider.set_position_wrt_parent(local);
                }
            }
            self.bodies[body].reach = reach;
            self.bodies[body].shape = SharedShape::compound(parts);
        }
        self.changed = true;
    }

    fn follow_on(&mut self, from: usize, to: usize, offset: Vec3) {
        let (turn, middle) = self.bodies[from].now;
        let (turned, earlier) = self.bodies[from].before;
        let now = (turn, middle + turn * offset);
        let speed = self.world.bodies.get(self.bodies[from].handle).map(|state| {
            let point = vector(now.1);
            (state.velocity_at_point(point), state.angvel())
        });
        let body = &mut self.bodies[to];
        (body.now, body.before) = (now, (turned, earlier + turned * offset));
        (body.moving, body.held) = (true, None);
        body.calm = quiet::Calm::at(now);
        if let Some(state) = self.world.bodies.get_mut(body.handle) {
            state.set_enabled(true);
            state.set_position(pose(now.0, now.1), true);
            if let Some((speed, spin)) = speed {
                state.set_linvel(speed, true);
                state.set_angvel(spin, true);
            }
        }
    }

    fn switch(&mut self, body: usize, enabled: bool, fixed: bool) {
        let body = &mut self.bodies[body];
        let Some(state) = self.world.bodies.get_mut(body.handle) else {
            return;
        };
        if !enabled {
            (body.moving, body.held) = (false, None);
            state.sleep();
            state.set_enabled(false);
            return;
        }
        state.set_enabled(true);
        let kind = if fixed {
            RigidBodyType::Fixed
        } else {
            RigidBodyType::Dynamic
        };
        if state.body_type() != kind {
            state.set_body_type(kind, true);
        }
    }

    pub fn strike(&mut self, breakable: usize, point: Vec3, impulse: Vec3, reach: f32) -> usize {
        let mut breakables = std::mem::take(&mut self.breakables);
        let target = &mut breakables[breakable];
        let broken = self.hurt(target, point, impulse.length(), reach, None);
        self.throw(target, point, impulse, reach, |_| true);
        self.breakables = breakables;
        broken
    }

    fn hurt(
        &mut self,
        breakable: &mut Breakable,
        point: Vec3,
        strength: f32,
        reach: f32,
        only: Option<usize>,
    ) -> usize {
        let count = breakable.seams.len();
        let Breakable {
            pieces,
            seams,
            leaders,
            first,
            ..
        } = &mut *breakable;
        seams.retain_mut(|seam| {
            let leader = leaders[seam.pieces[0]];
            if only.is_some_and(|only| only != leader) {
                return true;
            }
            let (turn, middle) = self.bodies[*first + leader].now;
            let place = middle + turn * (seam.middle - pieces[leader].center);
            seam.strength -= strength * nearness(place, point, reach);
            seam.strength > 0.0
        });
        breakable.weigh();
        let broken = count - breakable.seams.len();
        if broken > 0 {
            self.divide(breakable, false);
        }
        broken
    }

    fn throw(
        &mut self,
        breakable: &Breakable,
        point: Vec3,
        impulse: Vec3,
        reach: f32,
        takes: impl Fn(usize) -> bool,
    ) {
        let place = |piece: usize| self.bodies[breakable.first + piece].now.1;
        let weights: Vec<_> = (0..breakable.pieces.len())
            .filter(|piece| breakable.leaders[*piece] == *piece && takes(*piece))
            .map(|piece| (piece, nearness(place(piece), point, reach)))
            .filter(|(_, weight)| *weight > 0.0)
            .collect();
        let sum = weights.iter().map(|(_, weight)| weight).sum::<f32>().max(1.0);
        for (piece, weight) in weights {
            let handle = self.bodies[breakable.first + piece].handle;
            let group = breakable.group(piece);
            let mass: f32 = group.map(|piece| breakable.pieces[piece].mass).sum();
            if let Some(state) = self.world.bodies.get_mut(handle)
                && state.is_dynamic()
            {
                let added = vector(impulse * (weight / sum / mass));
                state.set_linvel(state.linvel() + added, true);
            }
        }
        self.changed = true;
    }

    pub(super) fn feel_hits(&mut self) {
        if self.breakables.is_empty() {
            return;
        }
        let mut breakables = std::mem::take(&mut self.breakables);
        for breakable in &mut breakables {
            if breakable.seams.is_empty() {
                continue;
            }
            let hits = self.hits(breakable);
            if hits[0].is_none() {
                continue;
            }
            let before = breakable.leaders.clone();
            let mut broken = 0;
            for hit in hits.iter().flatten() {
                let only = Some(breakable.leaders[hit.piece]);
                broken += self.hurt(breakable, hit.point, hit.impulse.length(), breakable.reach, only);
            }
            if broken > 0 {
                for hit in hits.iter().flatten() {
                    self.pass_on(breakable, &before, hit);
                }
            }
        }
        self.breakables = breakables;
    }

    fn pass_on(&mut self, breakable: &Breakable, before: &[usize], hit: &Hit) {
        let was = |piece: usize| before[piece] == before[hit.piece];
        let body = |piece: usize| breakable.first + breakable.leaders[piece];
        let moves = |handle| {
            let state = self.world.bodies.get(handle);
            state.filter(|state| state.is_dynamic()).map(|state| state.mass())
        };
        let anchored = (0..before.len()).any(|piece| was(piece) && breakable.pieces[piece].anchored);
        if !anchored || moves(self.bodies[body(hit.piece)].handle).is_none() {
            return;
        }
        let freed: f32 = (0..before.len())
            .filter(|piece| was(*piece) && moves(self.bodies[body(*piece)].handle).is_some())
            .filter(|piece| nearness(self.bodies[body(*piece)].now.1, hit.point, breakable.reach) > 0.0)
            .map(|piece| breakable.pieces[piece].mass)
            .sum();
        let weight = hit.striker.and_then(moves).unwrap_or(0.0);
        let kept = weight / (weight + freed).max(1e-6);
        let given = hit.impulse * (1.0 - kept);
        self.throw(breakable, hit.point, given, breakable.reach, was);
        let striker = hit.striker.and_then(|handle| self.world.bodies.get_mut(handle));
        if let Some(state) = striker.filter(|_| weight > 0.0) {
            state.set_linvel(state.linvel() + vector(hit.impulse * (kept / weight)), true);
        }
    }

    fn hits(&self, breakable: &Breakable) -> [Option<Hit>; MOST_HITS] {
        let mut hits = [None; MOST_HITS];
        let colliders = &self.world.colliders;
        for (piece, handle) in breakable.colliders.iter().enumerate() {
            for pair in self.world.narrow_phase.contact_pairs_with(*handle) {
                let first = pair.collider1 == *handle;
                let other = if first { pair.collider2 } else { pair.collider1 };
                let (strongest, normal) = pair.max_impulse();
                if strongest <= breakable.weakest {
                    continue;
                }
                let points = pair
                    .solver_manifolds()
                    .iter()
                    .flat_map(|manifold| &manifold.points);
                let Some(point) = points.max_by(|a, b| a.data.impulse.total_cmp(&b.data.impulse)) else {
                    continue;
                };
                let Some(holder) = colliders.get(pair.collider1) else {
                    continue;
                };
                let place = holder.position() * point.local_p1;
                let push = pair.total_impulse_magnitude() * if first { -1.0 } else { 1.0 };
                let hit = Hit {
                    piece,
                    point: Vec3::from_array(place.to_array()),
                    impulse: Vec3::from_array(normal.to_array()) * push,
                    striker: colliders.get(other).and_then(|other| other.parent()),
                };
                let power = |hit: &Option<Hit>| hit.as_ref().map_or(0.0, |hit| hit.impulse.length());
                let place = hits.iter().position(|other| power(other) < push.abs());
                if let Some(place) = place {
                    hits[place..].rotate_right(1);
                    hits[place] = Some(hit);
                }
            }
        }
        hits
    }

    pub fn seams(&self, breakable: usize) -> usize {
        self.breakables[breakable].seams.len()
    }

    pub fn piece_body(&self, breakable: usize, piece: usize) -> usize {
        let breakable = &self.breakables[breakable];
        breakable.first + breakable.leaders[piece]
    }

    pub fn pieces(&mut self, breakable: usize, mut moved: impl FnMut(usize, Affine3A)) {
        let mut breakables = std::mem::take(&mut self.breakables);
        let found = &mut breakables[breakable];
        for piece in 0..found.pieces.len() {
            let body = self.shown(found.first + found.leaders[piece]);
            let (_, turn, middle) = body.to_scale_rotation_translation();
            let place = (turn, middle + turn * found.offset(piece));
            if found.told[piece] != Some(place) {
                found.told[piece] = Some(place);
                moved(piece, Affine3A::from_rotation_translation(place.0, place.1));
            }
        }
        self.breakables = breakables;
    }
}

#[cfg(test)]
mod tests;
