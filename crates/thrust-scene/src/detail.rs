#[cfg(test)]
mod tests;

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::sync::Arc;
use std::time::Duration;
use thrust_asset::{Carving, Mesh};
use thrust_core::math::{Affine3A, Vec2, Vec3};
use thrust_core::{Error, QuickMap, Result, Workers, caught};

const NEAREST: f32 = 0.01;
const UNSEEN_SHARE: f32 = 0.2;
const PLANNED_SHARE: usize = 4;
const LEAST_MEMORY: usize = 100_000;
const JOBS_PER_THREAD: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DetailDesc {
    pub pixels: f32,
    pub triangles: usize,
    pub threads: usize,
    pub per_frame: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DetailView {
    pub eye: Vec3,
    pub forward: Vec3,
    pub half_angle: f32,
    pub pixels_per_radian: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DetailStats {
    pub shown_patches: usize,
    pub shown_triangles: usize,
    pub resident_triangles: usize,
    pub waiting: usize,
}

pub trait DetailHost {
    type Kept;
    type Shown;

    fn prepare(&mut self, model: usize, material: usize, patch: &Mesh) -> Result<Option<Self::Kept>>;
    fn show(&mut self, object: usize, kept: &Self::Kept) -> Result<Self::Shown>;
    fn hide(&mut self, object: usize, shown: Self::Shown) -> Result<()>;
    fn release(&mut self, model: usize, kept: Self::Kept) -> Result<()>;
}

type Key = (u32, u32);
type Asked = (Key, Arc<Carving>);
type Read = (Key, Result<Vec<Mesh>>);

struct Object {
    model: u32,
    carving: Arc<Carving>,
    transform: Affine3A,
    scale: f32,
}

struct Node<K> {
    meshes: Vec<Mesh>,
    patches: Vec<K>,
    asked: bool,
    wanted: u32,
}

struct Cut<S> {
    shown: Vec<Option<S>>,
    wanted: u32,
    refined: u32,
}

#[derive(Clone, Copy, PartialEq)]
struct Wish {
    error: f32,
    key: Key,
}

pub struct Detail<H: DetailHost> {
    desc: DetailDesc,
    models: Vec<Arc<Carving>>,
    objects: Vec<Object>,
    nodes: QuickMap<Key, Node<H::Kept>>,
    cuts: QuickMap<Key, Cut<H::Shown>>,
    open: BinaryHeap<Wish>,
    plan: Vec<Wish>,
    old: Vec<Key>,
    frame: u32,
    resident: usize,
    waiting: usize,
    stats: DetailStats,
    workers: Workers<Asked, Read>,
}

impl DetailView {
    pub fn half_angle(vertical_fov: f32, size: [u32; 2]) -> f32 {
        let side = Vec2::new(size[0] as f32 / size[1] as f32, 1.0).length();
        (side * (vertical_fov * 0.5).tan()).atan()
    }

    pub fn pixels_per_radian(vertical_fov: f32, size: [u32; 2]) -> f32 {
        size[1] as f32 * 0.5 / (vertical_fov * 0.5).tan()
    }
}

impl Eq for Wish {}

impl PartialOrd for Wish {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Wish {
    fn cmp(&self, other: &Self) -> Ordering {
        let order = self.error.total_cmp(&other.error);
        order.then_with(|| self.key.cmp(&other.key))
    }
}

impl Object {
    fn error(&self, group: u32, view: &DetailView) -> f32 {
        if group == self.carving.root() {
            return f32::INFINITY;
        }
        let group = self.carving.group(group);
        let center = self.transform.transform_point3(Vec3::from(group.center));
        let radius = group.radius * self.scale;
        let way = center - view.eye;
        let away = way.length();
        let turn = way.dot(view.forward) / away.max(NEAREST);
        let reach = view.half_angle + (radius / away.max(NEAREST)).min(1.0).asin();
        let seen = away <= radius || turn.clamp(-1.0, 1.0).acos() <= reach;
        let share = if seen { 1.0 } else { UNSEEN_SHARE };
        group.error * self.scale / (away - radius).max(NEAREST) * view.pixels_per_radian * share
    }
}

fn is_refined<S>(cuts: &QuickMap<Key, Cut<S>>, key: Key, frame: u32) -> bool {
    cuts.get(&key).is_some_and(|cut| cut.refined == frame)
}

fn triangles(carving: &Carving, group: u32) -> usize {
    carving.group(group).triangles as usize
}

impl<H: DetailHost> Detail<H> {
    pub fn new(desc: DetailDesc) -> Result<Self> {
        let sound = desc.pixels > 0.0 && desc.triangles >= LEAST_MEMORY && desc.threads > 0;
        if !sound {
            return Err(Error::new("scene.detail", format!("{desc:?} cannot be used")));
        }
        let workers = Workers::new(
            "scene.detail",
            desc.threads,
            desc.threads * JOBS_PER_THREAD,
            || {
                |(key, carving): Asked| {
                    let read = caught("scene.detail", || carving.read(key.1));
                    (key, read.flatten())
                }
            },
        )?;
        Ok(Self {
            desc,
            models: Vec::new(),
            objects: Vec::new(),
            nodes: QuickMap::default(),
            cuts: QuickMap::default(),
            open: BinaryHeap::new(),
            plan: Vec::new(),
            old: Vec::new(),
            frame: 0,
            resident: 0,
            waiting: 0,
            stats: DetailStats::default(),
            workers,
        })
    }

    pub fn add(&mut self, carving: Arc<Carving>, transform: Affine3A) -> usize {
        let scale = transform.matrix3.x_axis.length();
        let scale = scale.max(transform.matrix3.y_axis.length());
        let known = self.models.iter().position(|model| Arc::ptr_eq(model, &carving));
        let model = known.unwrap_or(self.models.len()) as u32;
        if known.is_none() {
            self.models.push(carving.clone());
        }
        self.objects.push(Object {
            model,
            carving,
            transform,
            scale: scale.max(transform.matrix3.z_axis.length()),
        });
        self.objects.len() - 1
    }

    pub fn transform(&self, object: usize) -> Affine3A {
        self.objects[object].transform
    }

    pub fn stats(&self) -> DetailStats {
        self.stats
    }

    pub fn is_settled(&self) -> bool {
        let refined = |wish: &Wish| is_refined(&self.cuts, wish.key, self.frame);
        self.frame > 0 && self.plan.iter().all(refined)
    }

    pub fn follow(&mut self, view: &DetailView, host: &mut H) -> Result<()> {
        self.frame += 1;
        while let Some((key, meshes)) = self.workers.take()? {
            self.waiting -= 1;
            let Some(node) = self.nodes.get_mut(&key) else {
                continue;
            };
            node.asked = false;
            match meshes {
                Ok(meshes) => {
                    node.meshes = meshes;
                    node.meshes.reverse();
                }
                Err(error) => {
                    self.resident -= triangles(&self.models[key.0 as usize], key.1);
                    return Err(error);
                }
            }
        }
        self.choose(view);
        self.prepare(host)?;
        self.swap(host)?;
        self.ask(host)
    }

    pub fn finish(&mut self, view: &DetailView, host: &mut H) -> Result<()> {
        self.follow(view, host)?;
        while !self.is_settled() {
            std::thread::sleep(Duration::from_millis(1));
            self.follow(view, host)?;
        }
        Ok(())
    }

    fn choose(&mut self, view: &DetailView) {
        self.plan.clear();
        self.open.clear();
        for (index, object) in (0..).zip(&self.objects) {
            let key = (index, object.carving.root());
            self.open.push(Wish {
                error: f32::INFINITY,
                key,
            });
        }
        let room = self.desc.triangles - self.desc.triangles / PLANNED_SHARE;
        let mut planned = 0;
        while let Some(wish) = self.open.pop() {
            let object = &self.objects[wish.key.0 as usize];
            let cut = self.cuts.get(&wish.key);
            if cut.is_some_and(|cut| cut.wanted == self.frame) {
                continue;
            }
            let node = self
                .nodes
                .entry((object.model, wish.key.1))
                .or_insert_with(|| Node {
                    meshes: Vec::new(),
                    patches: Vec::new(),
                    asked: false,
                    wanted: 0,
                });
            if node.wanted != self.frame {
                planned += triangles(&object.carving, wish.key.1);
                if planned > room && wish.error.is_finite() {
                    break;
                }
                node.wanted = self.frame;
            }
            let cut = self.cuts.entry(wish.key).or_insert_with(|| Cut {
                shown: Vec::new(),
                wanted: 0,
                refined: 0,
            });
            cut.wanted = self.frame;
            self.plan.push(wish);
            for patch in object.carving.patches(wish.key.1) {
                if patch.finer == Carving::NONE {
                    continue;
                }
                let key = (wish.key.0, patch.finer);
                let error = object.error(patch.finer, view);
                let wanted = |group: &u32| {
                    let cut = self.cuts.get(&(key.0, *group));
                    cut.is_some_and(|cut| cut.wanted == self.frame)
                };
                if error > self.desc.pixels && object.carving.coarser(patch.finer).iter().all(wanted) {
                    self.open.push(Wish { error, key });
                }
            }
        }
    }

    fn prepare(&mut self, host: &mut H) -> Result<()> {
        let mut left = self.desc.per_frame.max(1);
        for wish in &self.plan {
            let model = self.objects[wish.key.0 as usize].model;
            let patches = self.models[model as usize].patches(wish.key.1);
            let Some(node) = self.nodes.get_mut(&(model, wish.key.1)) else {
                continue;
            };
            while let Some(mesh) = node.meshes.last() {
                if left == 0 {
                    return Ok(());
                }
                let material = patches[node.patches.len()].material;
                let Some(kept) = host.prepare(model as usize, material.into(), mesh)? else {
                    return Ok(());
                };
                node.meshes.pop();
                node.patches.push(kept);
                left -= 1;
            }
        }
        Ok(())
    }

    fn swap(&mut self, host: &mut H) -> Result<()> {
        let frame = self.frame;
        for wish in &self.plan {
            let Object { model, carving, .. } = &self.objects[wish.key.0 as usize];
            let above = |group: &u32| is_refined(&self.cuts, (wish.key.0, *group), frame);
            let held = carving.coarser(wish.key.1).iter().all(above);
            let count = carving.group(wish.key.1).count as usize;
            let node = self.nodes.get(&(*model, wish.key.1));
            if held
                && node.is_some_and(|node| node.patches.len() == count)
                && let Some(cut) = self.cuts.get_mut(&wish.key)
            {
                cut.refined = frame;
                cut.shown.resize_with(count, || None);
            }
        }
        self.stats = DetailStats {
            resident_triangles: self.resident,
            waiting: self.waiting,
            ..DetailStats::default()
        };
        self.old.clear();
        self.old.extend(self.cuts.keys());
        for key in &self.old {
            let Object { model, carving, .. } = &self.objects[key.0 as usize];
            let own = is_refined(&self.cuts, *key, frame);
            for (index, patch) in carving.patches(key.1).iter().enumerate() {
                let wanted = own && !is_refined(&self.cuts, (key.0, patch.finer), frame);
                if wanted {
                    self.stats.shown_patches += 1;
                    self.stats.shown_triangles += patch.triangles();
                }
                let cut = self.cuts.get_mut(key);
                let Some(slot) = cut.and_then(|cut| cut.shown.get_mut(index)) else {
                    break;
                };
                match (wanted, slot.take()) {
                    (true, None) => {
                        let node = self.nodes.get(&(*model, key.1));
                        if let Some(kept) = node.and_then(|node| node.patches.get(index)) {
                            *slot = Some(host.show(key.0 as usize, kept)?);
                        }
                    }
                    (false, Some(shown)) => host.hide(key.0 as usize, shown)?,
                    (_, same) => *slot = same,
                }
            }
        }
        self.cuts.retain(|_, cut| cut.wanted == frame);
        Ok(())
    }

    fn ask(&mut self, host: &mut H) -> Result<()> {
        let frame = self.frame;
        self.nodes.retain(|_, node| {
            node.wanted == frame || node.asked || !node.patches.is_empty() || !node.meshes.is_empty()
        });
        self.old.clear();
        let idle = self
            .nodes
            .iter()
            .filter(|(_, node)| node.wanted != frame && !node.asked);
        self.old.extend(idle.map(|(key, _)| *key));
        self.old
            .sort_unstable_by_key(|key| std::cmp::Reverse(self.nodes[key].wanted));
        let most = self.desc.threads * JOBS_PER_THREAD;
        for index in 0..self.plan.len() {
            let (object, group) = self.plan[index].key;
            let model = self.objects[object as usize].model;
            let (key, carving) = ((model, group), self.models[model as usize].clone());
            let node = &self.nodes[&key];
            if node.asked || !node.meshes.is_empty() || !node.patches.is_empty() {
                continue;
            }
            if self.waiting >= most {
                break;
            }
            let triangles = triangles(&carving, group);
            while self.resident + triangles > self.desc.triangles
                && let Some(old) = self.old.pop()
            {
                self.drop_node(old, host)?;
            }
            if self.resident + triangles > self.desc.triangles && group != carving.root() {
                break;
            }
            self.workers.ask((key, carving))?;
            self.resident += triangles;
            self.waiting += 1;
            if let Some(node) = self.nodes.get_mut(&key) {
                node.asked = true;
            }
        }
        Ok(())
    }

    fn drop_node(&mut self, key: Key, host: &mut H) -> Result<()> {
        let Some(node) = self.nodes.remove(&key) else {
            return Ok(());
        };
        if node.meshes.is_empty() && node.patches.is_empty() {
            return Ok(());
        }
        self.resident -= triangles(&self.models[key.0 as usize], key.1);
        for kept in node.patches {
            host.release(key.0 as usize, kept)?;
        }
        Ok(())
    }

    pub fn clear(&mut self, host: &mut H) -> Result<()> {
        for (key, cut) in self.cuts.drain() {
            for shown in cut.shown.into_iter().flatten() {
                host.hide(key.0 as usize, shown)?;
            }
        }
        for (key, node) in self.nodes.drain() {
            for kept in node.patches {
                host.release(key.0 as usize, kept)?;
            }
        }
        while self.waiting > 0 && self.workers.wait().is_ok() {
            self.waiting -= 1;
        }
        self.resident = 0;
        self.objects.clear();
        self.models.clear();
        self.plan.clear();
        Ok(())
    }
}
