use crate::brush::Brush;
use crate::chunk::{CHUNK, Chunk, DEEP, Grain, Ground, Key, between, generate, home, place, slot};
use crate::net::Look;
use crate::view::Loaded;
use std::sync::Arc;
use thrust_core::math::{DVec3, IVec3};
use thrust_core::{Error, QuickMap, QuickSet, Result};

const FARTHEST: f64 = 1.0e9;

#[derive(Clone, Copy, Debug)]
pub struct SoilDesc {
    pub size: f32,
    pub most_chunks: usize,
    pub most_changed: usize,
    pub levels: u8,
    pub look: Look,
}

impl Default for SoilDesc {
    fn default() -> Self {
        Self {
            size: 0.25,
            most_chunks: 2048,
            most_changed: 1024,
            levels: 1,
            look: Look::Separate,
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

    pub(crate) fn count(&mut self, kind: u8, volume: f32) {
        match self.volumes.iter_mut().find(|(known, _)| *known == kind) {
            Some((_, sum)) => *sum += volume,
            None => self.volumes.push((kind, volume)),
        }
    }
}

pub struct Soil {
    pub(crate) desc: SoilDesc,
    pub(crate) ground: Arc<dyn Ground>,
    pub(crate) changed: QuickMap<IVec3, Arc<Chunk>>,
    pub(crate) loaded: QuickMap<Key, Loaded>,
    pub(crate) split: QuickSet<Key>,
    pub(crate) centers: Vec<DVec3>,
    pub(crate) cells: Vec<IVec3>,
    pub(crate) reach: f64,
    pub(crate) short: bool,
    pub(crate) leaving: Vec<Key>,
    pub(crate) frame: u64,
}

impl Soil {
    pub fn new(desc: SoilDesc, ground: impl Ground + 'static) -> Self {
        Self {
            desc,
            ground: Arc::new(ground),
            changed: QuickMap::default(),
            loaded: QuickMap::default(),
            split: QuickSet::default(),
            centers: Vec::new(),
            cells: Vec::new(),
            reach: 0.0,
            short: true,
            leaving: Vec::new(),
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
            let mut own: Option<Chunk> = None;
            let corner = key * CHUNK;
            let from = low.max(corner);
            let to = high.min(corner + CHUNK - 1);
            for voxel in between(from, to) {
                let before = match own.as_ref().or(known.map(|known| &**known)) {
                    Some(chunk) => chunk[slot(voxel)],
                    None => self.fresh(voxel),
                };
                let mut grain = before;
                apply(&mut grain, brush.distance(place(voxel, size)) / size);
                if grain == before {
                    continue;
                }
                own.get_or_insert_with(|| self.chunk(key))[slot(voxel)] = grain;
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
            if let Some(chunk) = own {
                fresh.push((key, chunk));
            }
        }
        self.replace(fresh)?;
        if touched[0].x <= touched[1].x {
            self.renew(touched[0], touched[1]);
        }
        Ok(moved)
    }

    pub(crate) fn replace(&mut self, fresh: Vec<(IVec3, Chunk)>) -> Result<()> {
        let new = fresh.iter().filter(|(key, _)| !self.changed.contains_key(key));
        if self.changed.len() + new.count() > self.desc.most_changed {
            return Err(Error::new("voxel.full", "too many chunks were changed"));
        }
        let fresh = fresh.into_iter().map(|(key, chunk)| (key, Arc::new(chunk)));
        self.changed.extend(fresh);
        Ok(())
    }

    pub(crate) fn chunk(&self, key: IVec3) -> Chunk {
        match self.changed.get(&key) {
            Some(known) => (**known).clone(),
            None => generate(&*self.ground, key, self.desc.size),
        }
    }

    pub(crate) fn grain(&self, voxel: IVec3) -> Grain {
        match self.changed.get(&home(voxel)) {
            Some(chunk) => chunk[slot(voxel)],
            None => self.fresh(voxel),
        }
    }

    fn fresh(&self, voxel: IVec3) -> Grain {
        let sample = self.ground.sample(place(voxel, self.desc.size));
        Grain::new(sample, self.desc.size)
    }
}
