use crate::brush::Brush;
use crate::chunk::{CHUNK, Chunk, DEEP, Grain, Ground, between, generate, home, place, slot};
use crate::task::{Built, Task, around};
use std::collections::HashMap;
use std::sync::Arc;
use thrust_core::math::{DVec3, IVec3};
use thrust_core::{Error, Result};

const FARTHEST: f64 = 1.0e9;

#[derive(Clone, Copy, Debug)]
pub struct SoilDesc {
    pub size: f32,
    pub most_chunks: usize,
    pub most_changed: usize,
}

impl Default for SoilDesc {
    fn default() -> Self {
        Self {
            size: 0.25,
            most_chunks: 2048,
            most_changed: 1024,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moved {
    pub volumes: Vec<(u8, f32)>,
}

impl Moved {
    pub fn total(&self) -> f32 {
        self.volumes.iter().map(|(_, volume)| volume).sum()
    }

    fn count(&mut self, kind: u8, volume: f32) {
        match self.volumes.iter_mut().find(|(known, _)| *known == kind) {
            Some((_, sum)) => *sum += volume,
            None => self.volumes.push((kind, volume)),
        }
    }
}

#[derive(Default)]
struct Loaded {
    version: u32,
    built: Option<u32>,
    busy: bool,
    seen: u64,
}

pub struct Soil {
    pub(crate) desc: SoilDesc,
    pub(crate) ground: Arc<dyn Ground>,
    pub(crate) changed: HashMap<IVec3, Arc<Chunk>>,
    loaded: HashMap<IVec3, Loaded>,
    centers: Vec<DVec3>,
    gone: Vec<IVec3>,
    frame: u64,
}

impl Soil {
    pub fn new(desc: SoilDesc, ground: impl Ground + 'static) -> Self {
        Self {
            desc,
            ground: Arc::new(ground),
            changed: HashMap::new(),
            loaded: HashMap::new(),
            centers: Vec::new(),
            gone: Vec::new(),
            frame: 0,
        }
    }

    pub fn side(&self) -> f64 {
        f64::from(self.desc.size) * f64::from(CHUNK)
    }

    pub fn changed_chunks(&self) -> usize {
        self.changed.len()
    }

    pub fn is_solid(&self, place: DVec3) -> bool {
        self.depth(place) < 0.0
    }

    pub fn follow(&mut self, centers: &[DVec3], reach: f32) {
        self.frame += 1;
        self.centers.clear();
        self.centers.extend_from_slice(centers);
        let side = self.side();
        for center in centers {
            let low = ((*center - f64::from(reach)) / side).floor().as_ivec3();
            let high = ((*center + f64::from(reach)) / side).floor().as_ivec3();
            for key in between(low, high) {
                let middle = (key.as_dvec3() + 0.5) * side;
                let beyond = ((middle - *center).abs() - side * 0.5).max(DVec3::ZERO);
                if beyond.length() > f64::from(reach) {
                    continue;
                }
                if let Some(chunk) = self.loaded.get_mut(&key) {
                    chunk.seen = self.frame;
                } else if self.loaded.len() < self.desc.most_chunks {
                    let chunk = Loaded {
                        seen: self.frame,
                        ..Loaded::default()
                    };
                    self.loaded.insert(key, chunk);
                }
            }
        }
        let far = f64::from(reach) + side * 0.5;
        let (frame, gone) = (self.frame, &mut self.gone);
        self.loaded.retain(|key, chunk| {
            let middle = (key.as_dvec3() + 0.5) * side;
            let keep = chunk.seen == frame
                || centers.iter().any(|center| {
                    let beyond = ((middle - *center).abs() - side * 0.5).max(DVec3::ZERO);
                    beyond.length() < far
                });
            if !keep {
                gone.push(*key);
            }
            keep
        });
    }

    pub fn gone(&mut self) -> impl Iterator<Item = IVec3> + '_ {
        self.gone.drain(..)
    }

    pub fn waiting(&self) -> usize {
        let stale = |chunk: &&Loaded| chunk.built != Some(chunk.version);
        self.loaded.values().filter(stale).count()
    }

    pub fn next_task(&mut self) -> Option<Task> {
        let side = self.side();
        let (centers, changed) = (&self.centers, &self.changed);
        let urgency = |key: &IVec3, chunk: &Loaded| {
            let middle = (key.as_dvec3() + 0.5) * side;
            let near = centers.iter().map(|center| center.distance_squared(middle));
            let is_new = chunk.built.is_none() || !changed.contains_key(key);
            (is_new, near.fold(f64::MAX, f64::min))
        };
        let (_, key) = self
            .loaded
            .iter()
            .filter(|(_, chunk)| !chunk.busy && chunk.built != Some(chunk.version))
            .map(|(key, chunk)| (urgency(key, chunk), *key))
            .min_by(|(a, first), (b, second)| {
                a.0.cmp(&b.0)
                    .then(a.1.total_cmp(&b.1))
                    .then(first.to_array().cmp(&second.to_array()))
            })?;
        let chunk = self.loaded.get_mut(&key)?;
        chunk.busy = true;
        let version = chunk.version;
        let mut near = [const { None }; 27];
        for (near, side) in near.iter_mut().zip(around()) {
            *near = self.changed.get(&(key + side)).cloned();
        }
        Some(Task {
            key,
            version,
            size: self.desc.size,
            ground: self.ground.clone(),
            near,
        })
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

    pub fn dig(&mut self, brush: &Brush, may: impl Fn(u8) -> bool) -> Result<Moved> {
        self.change(brush, |grain, distance| {
            if may(grain.kind) && -distance > grain.voxels() {
                grain.set(-distance);
            }
        })
    }

    pub fn fill(&mut self, brush: &Brush, kind: u8) -> Result<Moved> {
        self.change(brush, |grain, distance| {
            if distance < grain.voxels() {
                let was_solid = grain.is_solid();
                grain.set(distance);
                if grain.is_solid() && !was_solid {
                    grain.kind = kind;
                }
            }
        })
    }

    pub fn paint(&mut self, brush: &Brush, kind: u8) -> Result<()> {
        let paint = |grain: &mut Grain, distance: f32| {
            if distance < 0.0 {
                grain.kind = kind;
            }
        };
        self.change(brush, paint).map(|_| ())
    }

    fn change(&mut self, brush: &Brush, apply: impl Fn(&mut Grain, f32)) -> Result<Moved> {
        let size = self.desc.size;
        let [low, high] = brush.bounds();
        let is_near = low.abs().max(high.abs()).cmplt(DVec3::splat(FARTHEST)).all();
        if !is_near {
            return Err(Error::new("voxel.place", "the brush is too far away or broken"));
        }
        let low = (low / f64::from(size)).floor().as_ivec3() - DEEP as i32;
        let high = (high / f64::from(size)).ceil().as_ivec3() + DEEP as i32;
        let mut fresh = Vec::new();
        let mut moved = Moved::default();
        let mut touched = [IVec3::MAX, IVec3::MIN];
        for key in between(home(low), home(high)) {
            let known = self.changed.get(&key);
            let mut chunk = match known {
                Some(known) => (**known).clone(),
                None => generate(&*self.ground, key, size),
            };
            let corner = key * CHUNK;
            let from = low.max(corner);
            let to = high.min(corner + CHUNK - 1);
            let mut is_changed = false;
            for voxel in between(from, to) {
                let grain = &mut chunk[slot(voxel)];
                let before = *grain;
                apply(grain, brush.distance(place(voxel, size)) / size);
                if *grain == before {
                    continue;
                }
                is_changed = true;
                touched = [touched[0].min(voxel), touched[1].max(voxel)];
                let volume = (grain.share() - before.share()).abs() * size.powi(3);
                let kind = if before.is_solid() {
                    before.kind
                } else {
                    grain.kind
                };
                if volume > 0.0 {
                    moved.count(kind, volume);
                }
            }
            if is_changed {
                fresh.push((key, chunk));
            }
        }
        let new = fresh.iter().filter(|(key, _)| !self.changed.contains_key(key));
        if self.changed.len() + new.count() > self.desc.most_changed {
            return Err(Error::new("voxel.full", "too many chunks were changed"));
        }
        for (key, chunk) in fresh {
            self.changed.insert(key, Arc::new(chunk));
        }
        if touched[0].x <= touched[1].x {
            self.renew(touched[0], touched[1]);
        }
        Ok(moved)
    }

    fn renew(&mut self, low: IVec3, high: IVec3) {
        for key in between(home(low - CHUNK), home(high + 1)) {
            let first = key * CHUNK - 1;
            let last = first + CHUNK + 1;
            if low.cmple(last).all()
                && high.cmpge(first).all()
                && let Some(chunk) = self.loaded.get_mut(&key)
            {
                chunk.version += 1;
            }
        }
    }

    pub(crate) fn renew_all(&mut self) {
        self.loaded.values_mut().for_each(|chunk| chunk.version += 1);
    }

    pub(crate) fn grain(&self, voxel: IVec3) -> f32 {
        match self.changed.get(&home(voxel)) {
            Some(chunk) => chunk[slot(voxel)].voxels(),
            None => {
                let sample = self.ground.sample(place(voxel, self.desc.size));
                Grain::new(sample, self.desc.size).voxels()
            }
        }
    }

    pub(crate) fn kind(&self, voxel: IVec3) -> u8 {
        match self.changed.get(&home(voxel)) {
            Some(chunk) => chunk[slot(voxel)].kind,
            None => self.ground.sample(place(voxel, self.desc.size)).kind,
        }
    }
}
