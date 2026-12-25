#[cfg(test)]
mod tests;

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;
use thrust_asset::{Carving, Mesh};
use thrust_core::math::{Affine3A, Vec2, Vec3};
use thrust_core::{Error, Result};

const NEAREST: f32 = 0.01;
const UNSEEN_SHARE: f32 = 0.2;
const PLANNED_SHARE: usize = 4;
const LEAST_MEMORY: usize = 100_000;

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

    fn prepare(&mut self, object: usize, patch: &Mesh) -> Result<Option<Self::Kept>>;
    fn show(&mut self, object: usize, kept: &mut Self::Kept, shown: bool) -> Result<()>;
    fn release(&mut self, object: usize, kept: Self::Kept) -> Result<()>;
}

type Key = (u32, u32);
type Asked = (Key, Arc<Carving>);
type Read = (Key, Result<Vec<Mesh>>);

struct Object {
    carving: Arc<Carving>,
    transform: Affine3A,
    scale: f32,
}

struct Patch<K> {
    kept: K,
    shown: bool,
}

struct Node<K> {
    meshes: Vec<Mesh>,
    patches: Vec<Patch<K>>,
    asked: bool,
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
    objects: Vec<Object>,
    nodes: HashMap<Key, Node<H::Kept>>,
    open: BinaryHeap<Wish>,
    plan: Vec<Wish>,
    old: Vec<Key>,
    frame: u32,
    resident: usize,
    waiting: usize,
    stats: DetailStats,
    requests: Option<Sender<Asked>>,
    read: Receiver<Read>,
    threads: Vec<JoinHandle<()>>,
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

    fn triangles(&self, group: u32) -> usize {
        self.carving.group(group).triangles as usize
    }
}

impl<H: DetailHost> Detail<H> {
    pub fn new(desc: DetailDesc) -> Result<Self> {
        let sound = desc.pixels > 0.0 && desc.triangles >= LEAST_MEMORY && desc.threads > 0;
        if !sound {
            return Err(Error::new("scene.detail", format!("{desc:?} cannot be used")));
        }
        let (requests, queue) = channel::<Asked>();
        let (sender, read) = channel();
        let queue = Arc::new(Mutex::new(queue));
        let start = |index: usize| {
            let (queue, sender) = (queue.clone(), sender.clone());
            let next = move || queue.lock().unwrap_or_else(PoisonError::into_inner).recv().ok();
            let work = move || {
                while let Some((key, carving)) = next() {
                    if sender.send((key, carving.read(key.1))).is_err() {
                        return;
                    }
                }
            };
            let named = std::thread::Builder::new().name(format!("detail {index}"));
            named.spawn(work).map_err(Error::wrap("scene.detail", "thread"))
        };
        Ok(Self {
            desc,
            objects: Vec::new(),
            nodes: HashMap::new(),
            open: BinaryHeap::new(),
            plan: Vec::new(),
            old: Vec::new(),
            frame: 0,
            resident: 0,
            waiting: 0,
            stats: DetailStats::default(),
            requests: Some(requests),
            read,
            threads: (0..desc.threads).map(start).collect::<Result<_>>()?,
        })
    }

    pub fn add(&mut self, carving: Arc<Carving>, transform: Affine3A) -> usize {
        let scale = transform.matrix3.x_axis.length();
        let scale = scale.max(transform.matrix3.y_axis.length());
        self.objects.push(Object {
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
        let refined = |wish: &Wish| {
            self.nodes
                .get(&wish.key)
                .is_some_and(|node| node.refined == self.frame)
        };
        self.frame > 0 && self.plan.iter().all(refined)
    }

    pub fn follow(&mut self, view: &DetailView, host: &mut H) -> Result<()> {
        self.frame += 1;
        while let Ok((key, meshes)) = self.read.try_recv() {
            self.waiting -= 1;
            if let Some(node) = self.nodes.get_mut(&key) {
                node.meshes = meshes?;
                node.meshes.reverse();
                node.asked = false;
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
            let node = self.nodes.get(&wish.key);
            if node.is_some_and(|node| node.wanted == self.frame) {
                continue;
            }
            planned += object.triangles(wish.key.1);
            if planned > room && wish.error.is_finite() {
                break;
            }
            let node = self.nodes.entry(wish.key).or_insert_with(|| Node {
                meshes: Vec::new(),
                patches: Vec::new(),
                asked: false,
                wanted: 0,
                refined: 0,
            });
            node.wanted = self.frame;
            self.plan.push(wish);
            for patch in object.carving.patches(wish.key.1) {
                if patch.finer == Carving::NONE {
                    continue;
                }
                let key = (wish.key.0, patch.finer);
                let error = object.error(patch.finer, view);
                let wanted = |group: &u32| {
                    let node = self.nodes.get(&(key.0, *group));
                    node.is_some_and(|node| node.wanted == self.frame)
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
            let Some(node) = self.nodes.get_mut(&wish.key) else {
                continue;
            };
            while let Some(mesh) = node.meshes.last() {
                if left == 0 {
                    return Ok(());
                }
                let Some(kept) = host.prepare(wish.key.0 as usize, mesh)? else {
                    return Ok(());
                };
                node.meshes.pop();
                node.patches.push(Patch { kept, shown: false });
                left -= 1;
            }
        }
        Ok(())
    }

    fn swap(&mut self, host: &mut H) -> Result<()> {
        let frame = self.frame;
        for wish in &self.plan {
            let carving = &self.objects[wish.key.0 as usize].carving;
            let above = |group: &u32| {
                let node = self.nodes.get(&(wish.key.0, *group));
                node.is_some_and(|node| node.refined == frame)
            };
            let held = carving.coarser(wish.key.1).iter().all(above);
            let count = carving.group(wish.key.1).count as usize;
            if let Some(node) = self.nodes.get_mut(&wish.key)
                && held
                && node.patches.len() == count
            {
                node.refined = frame;
            }
        }
        self.stats = DetailStats {
            resident_triangles: self.resident,
            waiting: self.waiting,
            ..DetailStats::default()
        };
        self.old.clear();
        self.old.extend(self.nodes.keys());
        for key in &self.old {
            let carving = &self.objects[key.0 as usize].carving;
            let Some(node) = self.nodes.get(key) else {
                continue;
            };
            let refined = node.refined == frame;
            for (index, patch) in carving.patches(key.1).iter().enumerate().take(node.patches.len()) {
                let finer = self.nodes.get(&(key.0, patch.finer));
                let shown = refined && finer.is_none_or(|node| node.refined != frame);
                if shown {
                    self.stats.shown_patches += 1;
                    self.stats.shown_triangles += patch.triangles();
                }
                let Some(own) = self
                    .nodes
                    .get_mut(key)
                    .and_then(|node| node.patches.get_mut(index))
                else {
                    break;
                };
                if own.shown != shown {
                    own.shown = shown;
                    host.show(key.0 as usize, &mut own.kept, shown)?;
                }
            }
        }
        Ok(())
    }

    fn ask(&mut self, host: &mut H) -> Result<()> {
        self.old.retain(|key| {
            self.nodes
                .get(key)
                .is_some_and(|node| node.wanted != self.frame && !node.asked)
        });
        let frame = self.frame;
        self.nodes.retain(|_, node| {
            node.wanted == frame || node.asked || !node.patches.is_empty() || !node.meshes.is_empty()
        });
        self.old.retain(|key| self.nodes.contains_key(key));
        self.old
            .sort_unstable_by_key(|key| std::cmp::Reverse(self.nodes[key].wanted));
        let most = self.desc.threads * 8;
        for index in 0..self.plan.len() {
            let key = self.plan[index].key;
            let object = &self.objects[key.0 as usize];
            let node = &self.nodes[&key];
            if node.asked || !node.meshes.is_empty() || !node.patches.is_empty() {
                continue;
            }
            if self.waiting >= most {
                break;
            }
            let triangles = object.triangles(key.1);
            let carving = object.carving.clone();
            while self.resident + triangles > self.desc.triangles
                && let Some(old) = self.old.pop()
            {
                self.drop_node(old, host)?;
            }
            if self.resident + triangles > self.desc.triangles && key.1 != carving.root() {
                break;
            }
            let queue = self.requests.as_ref();
            if !queue.is_some_and(|queue| queue.send((key, carving)).is_ok()) {
                return Err(Error::new("scene.detail", "the readers stopped"));
            }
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
        self.resident -= self.objects[key.0 as usize].triangles(key.1);
        for patch in node.patches {
            host.release(key.0 as usize, patch.kept)?;
        }
        Ok(())
    }

    pub fn clear(&mut self, host: &mut H) -> Result<()> {
        for (key, node) in self.nodes.drain() {
            for mut patch in node.patches {
                if patch.shown {
                    host.show(key.0 as usize, &mut patch.kept, false)?;
                }
                host.release(key.0 as usize, patch.kept)?;
            }
        }
        while self.waiting > 0 && self.read.recv().is_ok() {
            self.waiting -= 1;
        }
        self.resident = 0;
        self.objects.clear();
        self.plan.clear();
        Ok(())
    }
}

impl<H: DetailHost> Drop for Detail<H> {
    fn drop(&mut self) {
        self.requests = None;
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}
