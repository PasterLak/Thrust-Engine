use super::patch::{Bounds, GroundVertex, Key, PATCH_VERTICES, Scratch};
use super::{Ground, SPLIT_REACH};
use bytemuck::Zeroable;
use std::f64::consts::FRAC_PI_2;
use thrust_core::math::DVec3;
use thrust_core::{Error, QuickMap, Result, Workers, caught};

const WORKERS: usize = 3;
const JOBS: usize = 12;
const FACES: usize = 6;
const MOST_WISHES: usize = 256;
const SMALLEST_REACH: f64 = 1.1;
const DEEPEST: u8 = 24;
const FRAMES_TO_FREE: u64 = 3;

#[derive(Clone, Copy, Debug)]
pub struct ShownPatch {
    pub slot: usize,
    pub way: DVec3,
    pub radius: f64,
    pub size: f64,
    pub fades: f64,
}

struct Job {
    key: Key,
    slot: usize,
    size: f64,
    vertices: Vec<GroundVertex>,
    bounds: Result<Bounds>,
}

#[derive(Clone, Copy)]
struct Tree {
    key: Key,
    bounds: Bounds,
    middle: DVec3,
    along: DVec3,
    ready: bool,
    seen: u64,
}

struct Wish {
    key: Key,
    rank: f64,
}

pub struct Forest {
    ground: Ground,
    radius: f64,
    depth: u8,
    trees: Vec<Option<Tree>>,
    slots: QuickMap<Key, usize>,
    wishes: Vec<Wish>,
    shown: Vec<ShownPatch>,
    spare: Vec<Vec<GroundVertex>>,
    workers: Workers<Job, Job>,
    frame: u64,
    behind: bool,
    reach: f64,
    sight: f64,
    starved: bool,
    shrunk: u64,
}

impl Forest {
    pub fn new(ground: Ground, radius: f64) -> Result<Self> {
        if ground.patches < 64 || ground.finest <= 0.0 || radius <= 0.0 {
            return Err(Error::new(
                "ground.limits",
                "a ground needs 64 patches, a cell and a radius",
            ));
        }
        let levels = (radius * FRAC_PI_2 / 32.0 / ground.finest).log2().ceil();
        let workers = Workers::new("ground.thread", WORKERS, JOBS, || {
            let (relief, mut scratch) = (ground.relief.clone(), Scratch::new());
            move |mut job: Job| {
                job.bounds = caught("ground.thread", || {
                    scratch.build(job.key, radius, job.size, &*relief, &mut job.vertices)
                });
                job
            }
        })?;
        Ok(Self {
            radius,
            depth: levels.clamp(0.0, f64::from(DEEPEST)) as u8,
            trees: vec![None; ground.patches],
            slots: QuickMap::with_capacity_and_hasher(ground.patches * 2, Default::default()),
            wishes: Vec::with_capacity(MOST_WISHES),
            shown: Vec::with_capacity(ground.patches),
            spare: vec![vec![GroundVertex::zeroed(); PATCH_VERTICES]; JOBS],
            workers,
            frame: 0,
            behind: true,
            reach: SPLIT_REACH,
            sight: 0.0,
            starved: false,
            shrunk: 0,
            ground,
        })
    }

    pub fn ground(&self) -> &Ground {
        &self.ground
    }

    pub fn shown(&self) -> &[ShownPatch] {
        &self.shown
    }

    pub fn is_behind(&self) -> bool {
        self.behind
    }

    pub fn follow(
        &mut self,
        eye: DVec3,
        mut write: impl FnMut(usize, &[GroundVertex]) -> Result<()>,
    ) -> Result<()> {
        self.take(&mut write)?;
        self.frame += 1;
        self.sight = self.horizon(eye.length());
        self.fit();
        self.shown.clear();
        self.wishes.clear();
        for face in 0..FACES as u8 {
            let key = Key {
                face,
                level: 0,
                x: 0,
                y: 0,
            };
            if self.is_ready(key) {
                self.walk(key, eye);
            } else {
                self.wish(key, -1.0);
            }
        }
        self.behind = !self.wishes.is_empty() || self.spare.len() < JOBS;
        self.order()
    }

    pub fn finish(
        &mut self,
        eye: DVec3,
        mut write: impl FnMut(usize, &[GroundVertex]) -> Result<()>,
    ) -> Result<()> {
        let mut idle = 0;
        while idle < 3 {
            while self.spare.len() < JOBS {
                let job = self.workers.wait()?;
                self.keep(job, &mut write)?;
            }
            self.follow(eye, &mut write)?;
            let settled = !self.starved || self.reach <= SMALLEST_REACH;
            idle = if settled && self.spare.len() == JOBS {
                idle + 1
            } else {
                0
            };
        }
        Ok(())
    }

    fn fit(&mut self) {
        if self.starved {
            if self.frame >= self.shrunk + FRAMES_TO_FREE {
                self.reach = (self.reach * 0.98).max(SMALLEST_REACH);
                self.shrunk = self.frame;
            }
        } else if !self.behind && self.shown.len() * 3 < self.trees.len() * 2 {
            self.reach = (self.reach * 1.002).min(SPLIT_REACH);
        }
        self.starved = false;
    }

    fn take(&mut self, write: &mut impl FnMut(usize, &[GroundVertex]) -> Result<()>) -> Result<()> {
        while let Some(job) = self.workers.take()? {
            self.keep(job, write)?;
        }
        Ok(())
    }

    fn keep(&mut self, job: Job, write: &mut impl FnMut(usize, &[GroundVertex]) -> Result<()>) -> Result<()> {
        let written = job
            .bounds
            .and_then(|bounds| write(job.slot, &job.vertices).map(|()| bounds));
        self.spare.push(job.vertices);
        match written {
            Ok(bounds) => {
                if let Some(tree) = &mut self.trees[job.slot] {
                    tree.bounds = bounds;
                    tree.ready = true;
                }
                Ok(())
            }
            Err(error) => {
                self.slots.remove(&job.key);
                self.trees[job.slot] = None;
                Err(error)
            }
        }
    }

    fn size(&self, level: u8) -> f64 {
        self.radius * FRAC_PI_2 / f64::from(1u32 << level)
    }

    fn is_ready(&mut self, key: Key) -> bool {
        let Some(slot) = self.slots.get(&key) else {
            return false;
        };
        self.trees[*slot].as_mut().is_some_and(|tree| {
            tree.seen = self.frame;
            tree.ready
        })
    }

    fn horizon(&self, radius: f64) -> f64 {
        (self.radius / radius.max(self.radius)).acos()
    }

    fn middle(&self, key: Key) -> DVec3 {
        let tree = self.slots.get(&key).and_then(|slot| self.trees[*slot].as_ref());
        tree.map_or_else(|| key.direction(0.5, 0.5), |tree| tree.middle)
    }

    fn is_hidden(&self, level: u8, middle: DVec3, top: f64, eye: DVec3) -> bool {
        let wide = self.size(level) * 0.9 / self.radius;
        eye.angle_between(middle) > self.sight + self.horizon(top) + wide
    }

    fn away(&self, tree: &Tree, eye: DVec3) -> f64 {
        let half = self.size(tree.key.level) * 0.5;
        let way = eye - tree.bounds.center;
        let up = tree.bounds.center.normalize();
        let along = (tree.along - up * tree.along.dot(up)).normalize();
        let across = up.cross(along);
        let past = |way: f64, half: f64| (way.abs() - half).max(0.0);
        let flat = DVec3::new(
            past(way.dot(along), half * 1.1),
            past(way.dot(across), half * 1.1),
            past(way.dot(up), tree.bounds.rise.max(half * 0.3)),
        );
        flat.length()
    }

    fn wish(&mut self, key: Key, rank: f64) {
        if !self.slots.contains_key(&key) && self.wishes.len() < MOST_WISHES {
            self.wishes.push(Wish { key, rank });
        }
    }

    fn walk(&mut self, key: Key, eye: DVec3) {
        let Some((slot, tree)) = self
            .slots
            .get(&key)
            .and_then(|slot| Some((*slot, self.trees[*slot]?)))
        else {
            return;
        };
        let (size, top) = (self.size(key.level), tree.bounds.top);
        if self.is_hidden(key.level, tree.middle, top, eye) {
            return;
        }
        let away = self.away(&tree, eye);
        if key.level < self.depth && away < self.reach * size {
            let mut whole = true;
            for child in key.children() {
                let hidden = self.is_hidden(child.level, self.middle(child), top + size * 0.02, eye);
                if !hidden && !self.is_ready(child) {
                    whole = false;
                    self.wish(child, f64::from(key.level) + away.max(0.0) / size);
                }
            }
            if whole {
                for child in key.children() {
                    if self.is_ready(child) {
                        self.walk(child, eye);
                    }
                }
                return;
            }
        }
        self.shown.push(ShownPatch {
            slot,
            way: tree.bounds.center - eye,
            radius: tree.bounds.radius,
            fades: size * self.reach * 2.0,
            size,
        });
    }

    fn free_slot(&mut self) -> Option<usize> {
        if self.slots.len() < self.trees.len() {
            return self.trees.iter().position(Option::is_none);
        }
        let trees = self.trees.iter().enumerate();
        let old = trees.filter_map(|(slot, tree)| tree.as_ref().map(|tree| (slot, tree)));
        let old = old.filter(|(_, tree)| tree.ready && tree.seen + 1 < self.frame && tree.key.level > 0);
        let (slot, tree) = old.min_by_key(|(_, tree)| tree.seen)?;
        self.slots.remove(&tree.key);
        Some(slot)
    }

    fn order(&mut self) -> Result<()> {
        self.wishes.sort_unstable_by(|a, b| b.rank.total_cmp(&a.rank));
        while !self.spare.is_empty() {
            let Some(wish) = self.wishes.pop() else {
                return Ok(());
            };
            let Some(slot) = self.free_slot() else {
                self.starved = true;
                return Ok(());
            };
            let Some(vertices) = self.spare.pop() else {
                return Ok(());
            };
            let bounds = Bounds {
                center: DVec3::ZERO,
                radius: 0.0,
                top: 0.0,
                rise: 0.0,
            };
            self.slots.insert(wish.key, slot);
            self.trees[slot] = Some(Tree {
                key: wish.key,
                bounds,
                middle: wish.key.direction(0.5, 0.5),
                along: wish.key.direction(1.0, 0.5) - wish.key.direction(0.0, 0.5),
                ready: false,
                seen: self.frame,
            });
            let job = Job {
                key: wish.key,
                slot,
                size: self.size(wish.key.level),
                vertices,
                bounds: Ok(bounds),
            };
            self.workers.ask(job)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod cracks;

#[cfg(test)]
mod tests {
    use super::super::{GroundLook, Relief, Rough};
    use super::*;
    use std::sync::Arc;

    const RADIUS: f64 = 6.371e6;

    #[test]
    fn a_landing_shows_every_place_once_and_stays_in_its_limit() {
        [1280, 512].into_iter().for_each(land);
    }

    struct Broken;

    impl Relief for Broken {
        fn height(&self, _: DVec3, _: f64) -> f64 {
            panic!("no height here")
        }

        fn look(&self, _: DVec3, _: f64, _: f64) -> GroundLook {
            panic!("no look here")
        }

        fn highest(&self) -> f64 {
            0.0
        }
    }

    #[test]
    fn a_broken_relief_is_an_error_every_time_and_never_a_wait() {
        let mut forest = Forest::new(Ground::new(0, Arc::new(Broken)), RADIUS).expect("forest");
        for _ in 0..JOBS * 2 {
            let error = forest.finish(DVec3::Y * RADIUS * 2.0, |_, _| Ok(())).unwrap_err();
            assert_eq!(error.message, "no height here");
        }
    }

    #[test]
    fn a_patch_that_could_not_be_written_is_asked_for_again() {
        let mut forest =
            Forest::new(Ground::new(0, Arc::new(Rough::earth(RADIUS, 3))), RADIUS).expect("forest");
        let eye = DVec3::Y * RADIUS * 3.0;
        for _ in 0..JOBS * 2 {
            assert!(
                forest
                    .finish(eye, |_, _| Err(Error::new("test", "full")))
                    .is_err()
            );
        }
        forest.finish(eye, |_, _| Ok(())).expect("patches");
        assert!(!forest.shown().is_empty());
    }

    fn land(patches: usize) {
        let relief = Rough::earth(RADIUS, 3);
        let up = DVec3::new(0.1, 1.0, 0.05).normalize();
        let floor = RADIUS + relief.height(up, 1.0);
        let ground = Ground {
            patches,
            ..Ground::new(0, Arc::new(relief))
        };
        let mut forest = Forest::new(ground, RADIUS).expect("forest");
        for height in [4.0e7, 4.0e5, 2.0e4, 900.0, 2.0] {
            let eye = up * (floor + height);
            forest.finish(eye, |_, _| Ok(())).expect("patches");
            let shown = forest.shown().to_vec();
            println!(
                "{height} m: {} patches, {} used, reach {:.2}",
                shown.len(),
                forest.slots.len(),
                forest.reach
            );
            assert!(shown.len() < 900);
            for step in 0..200 {
                let angle = f64::from(step) * 2.4;
                let away = (height * 3.0 + 20.0) * f64::from(step) / 200.0 / RADIUS;
                let side = up.any_orthonormal_vector();
                let other = up.cross(side);
                let spot = (up + (side * angle.cos() + other * angle.sin()) * away.min(0.4)).normalize();
                let covers = |key: &Key| {
                    let [n, u, v] = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)].map(|(u, v)| {
                        Key {
                            level: 0,
                            x: 0,
                            y: 0,
                            ..*key
                        }
                        .direction(0.5 + u / 2.0, 0.5 + v / 2.0)
                    });
                    let (u, v) = ((u - n * u.dot(n)).normalize(), (v - n * v.dot(n)).normalize());
                    let across = f64::from(1u32 << key.level);
                    let part = |axis: DVec3| (spot.dot(axis).atan2(spot.dot(n)) / FRAC_PI_2 + 0.5) * across;
                    let inside = |part: f64, tile: u32| part >= f64::from(tile) && part < f64::from(tile + 1);
                    inside(part(u), key.x) && inside(part(v), key.y)
                };
                let keys = shown
                    .iter()
                    .filter_map(|patch| forest.trees[patch.slot].map(|tree| tree.key));
                let count = keys.filter(covers).count();
                assert_eq!(count, 1, "{height} {step} {count}");
            }
            let nearest = shown.iter().map(|patch| patch.size).fold(f64::MAX, f64::min);
            assert!(nearest / 32.0 < (height * 0.02).max(1.0), "{height} {nearest}");
        }
    }
}
