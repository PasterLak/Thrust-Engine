use crate::chunk::{CHUNK, Chunk, Key, between};
use crate::soil::Soil;
use crate::task::{Built, Task};
use std::collections::HashSet;
use std::sync::Arc;
use thrust_core::math::{DVec3, IVec3};

const LEVELS: u8 = 8;
const STAY: f64 = 1.15;

#[derive(Default)]
pub(crate) struct Loaded {
    pub version: u32,
    built: Option<u32>,
    busy: bool,
    seen: u64,
}

fn beyond(key: Key, side: f64, center: DVec3) -> f64 {
    let own = side * f64::from(key.scale());
    let middle = (key.at.as_dvec3() + 0.5) * own;
    ((middle - center).abs() - own * 0.5).max(DVec3::ZERO).length()
}

fn nearest(key: Key, side: f64, centers: &[DVec3]) -> f64 {
    let far = centers.iter().map(|center| beyond(key, side, *center));
    far.fold(f64::MAX, f64::min)
}

impl Soil {
    fn top(&self) -> u8 {
        self.desc.levels.clamp(1, LEVELS) - 1
    }

    pub(crate) fn margin(&self) -> i32 {
        i32::from(self.top() > 0)
    }

    pub fn follow(&mut self, centers: &[DVec3], reach: f32) {
        self.centers.clear();
        self.centers.extend_from_slice(centers);
        let (side, reach) = (self.side(), f64::from(reach));
        let cells = centers
            .iter()
            .map(|center| (*center / side * 8.0).round().as_ivec3());
        if !self.short && self.reach == reach && cells.clone().eq(self.cells.iter().copied()) {
            return;
        }
        self.cells.clear();
        self.cells.extend(cells);
        (self.reach, self.short) = (reach, false);
        self.frame += 1;
        let top = self.top();
        let whole = reach * f64::from(1u32 << top);
        let before = std::mem::take(&mut self.split);
        for center in centers {
            let own = side * f64::from(1u32 << top);
            let low = ((*center - whole) / own).floor().as_ivec3();
            let high = ((*center + whole) / own).floor().as_ivec3();
            for at in between(low, high) {
                let key = Key { level: top, at };
                if nearest(key, side, centers) <= whole {
                    self.visit(key, &before);
                }
            }
        }
        let far = whole + side * f64::from(1u32 << top) * 0.5;
        let (frame, split, leaving) = (self.frame, &self.split, &mut self.leaving);
        self.loaded.retain(|key, chunk| {
            let edge = key.level == top && !split.contains(key);
            let keep = chunk.seen == frame || edge && nearest(*key, side, centers) < far;
            if !keep && chunk.built.is_some() {
                leaving.push(*key);
            }
            keep
        });
    }

    fn visit(&mut self, key: Key, before: &HashSet<Key>) {
        if self.split.contains(&key) {
            return;
        }
        if let Some(below) = key.level.checked_sub(1) {
            let stay = if before.contains(&key) { STAY } else { 1.0 };
            let near = self.reach * f64::from(1u32 << below) * stay;
            if nearest(key, self.side(), &self.centers) < near {
                self.split.insert(key);
                for part in between(IVec3::ZERO, IVec3::ONE) {
                    let at = key.at * 2 + part;
                    self.visit(Key { level: below, at }, before);
                }
                return;
            }
        }
        if let Some(chunk) = self.loaded.get_mut(&key) {
            chunk.seen = self.frame;
        } else if self.loaded.len() < self.desc.most_chunks {
            self.leaving.retain(|gone| *gone != key);
            let seen = self.frame;
            let chunk = Loaded {
                seen,
                ..Loaded::default()
            };
            self.loaded.insert(key, chunk);
        } else {
            self.short = true;
        }
    }

    pub fn gone(&mut self) -> impl Iterator<Item = Key> + use<> {
        let mut gone = Vec::new();
        if !self.leaving.is_empty() {
            let new: Vec<Key> = self
                .loaded
                .iter()
                .filter(|(_, chunk)| chunk.built.is_none())
                .map(|(key, _)| *key)
                .collect();
            self.leaving.retain(|old| {
                let waits = new.iter().any(|key| key.overlaps(*old));
                if !waits {
                    gone.push(*old);
                }
                waits
            });
        }
        gone.into_iter()
    }

    pub fn waiting(&self) -> usize {
        let stale = |chunk: &&Loaded| chunk.built != Some(chunk.version);
        self.loaded.values().filter(stale).count()
    }

    pub fn next_task(&mut self) -> Option<Task> {
        let side = self.side();
        let (centers, changed) = (&self.centers, &self.changed);
        let urgency = |key: &Key, chunk: &Loaded| {
            let is_new = chunk.built.is_none() || key.level > 0 || !changed.contains_key(&key.at);
            (is_new, nearest(*key, side, centers))
        };
        let (_, key) = self
            .loaded
            .iter()
            .filter(|(_, chunk)| !chunk.busy && chunk.built != Some(chunk.version))
            .map(|(key, chunk)| (urgency(key, chunk), *key))
            .min_by(|(a, first), (b, second)| {
                a.0.cmp(&b.0)
                    .then(a.1.total_cmp(&b.1))
                    .then(first.level.cmp(&second.level))
                    .then(first.at.to_array().cmp(&second.at.to_array()))
            })?;
        let chunk = self.loaded.get_mut(&key)?;
        chunk.busy = true;
        let version = chunk.version;
        Some(Task {
            key,
            version,
            size: self.desc.size,
            margin: self.margin(),
            look: self.desc.look,
            ground: self.ground.clone(),
            known: self.known(key),
        })
    }

    fn known(&self, key: Key) -> Vec<(IVec3, Arc<Chunk>)> {
        let low = key.at * key.scale() - 1;
        let high = low + key.scale() + 1;
        let near = self.changed.iter();
        let near = near.filter(|(at, _)| at.cmpge(low).all() && at.cmple(high).all());
        let mut near: Vec<_> = near.map(|(at, chunk)| (*at, chunk.clone())).collect();
        near.sort_unstable_by_key(|(at, _)| at.to_array());
        near
    }

    pub fn accept(&mut self, built: &Built) -> bool {
        let Some(chunk) = self.loaded.get_mut(&built.key) else {
            return false;
        };
        if !chunk.busy {
            return false;
        }
        chunk.busy = false;
        chunk.built = Some(built.version);
        true
    }

    pub(crate) fn renew(&mut self, low: IVec3, high: IVec3) {
        let margin = self.margin();
        for (key, chunk) in &mut self.loaded {
            let first = (key.at * CHUNK - 1 - margin) * key.scale();
            let last = (key.at * CHUNK + CHUNK + margin) * key.scale();
            if low.cmple(last).all() && high.cmpge(first).all() {
                chunk.version += 1;
            }
        }
    }

    pub(crate) fn renew_all(&mut self) {
        self.loaded.values_mut().for_each(|chunk| chunk.version += 1);
    }
}
