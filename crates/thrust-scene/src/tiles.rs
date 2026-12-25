use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;
use thrust_core::math::{DVec2, dvec2};
use thrust_core::world::{Origin, Place};
use thrust_core::{Error, Result};

const LEAST_REACH: f64 = 1.0;
const PLANNED: f64 = 0.125;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TileSpot {
    pub level: u8,
    pub x: i64,
    pub z: i64,
}

#[derive(Clone, Copy, Debug)]
pub struct TileDesc {
    pub side: u32,
    pub levels: u8,
    pub reach: f32,
    pub far: f32,
    pub most: usize,
    pub threads: usize,
    pub per_frame: usize,
}

pub trait TileHost {
    type Tile: Send + 'static;
    type Kept;

    fn prepare(&mut self, spot: TileSpot, tile: &mut Self::Tile) -> Result<Option<Self::Kept>>;
    fn show(&mut self, spot: TileSpot, kept: &mut Self::Kept, shown: bool) -> Result<()>;
    fn release(&mut self, spot: TileSpot, kept: Self::Kept) -> Result<()>;
}

enum State<H: TileHost> {
    Asked,
    Made(H::Tile),
    Ready { kept: H::Kept, shown: bool },
}

type Maker<T> = dyn Fn(TileSpot) -> T + Send + Sync;

struct Orders {
    queue: Mutex<(Vec<TileSpot>, bool)>,
    wake: Condvar,
}

pub struct Tiles<H: TileHost> {
    desc: TileDesc,
    make: Arc<Maker<H::Tile>>,
    orders: Arc<Orders>,
    threads: Vec<JoinHandle<()>>,
    made: Receiver<(TileSpot, H::Tile)>,
    nodes: HashMap<TileSpot, State<H>>,
    wanted: HashSet<TileSpot>,
    split: HashSet<TileSpot>,
    roots: Vec<TileSpot>,
    cover: HashSet<TileSpot>,
    planned: Option<DVec2>,
}

impl TileSpot {
    pub fn side(self, finest: u32) -> f64 {
        f64::from(finest) * (1u64 << self.level) as f64
    }

    pub fn corner(self, finest: u32) -> DVec2 {
        dvec2(self.x as f64, self.z as f64) * self.side(finest)
    }

    fn children(self) -> [Self; 4] {
        [[0, 0], [1, 0], [0, 1], [1, 1]].map(|[right, down]| Self {
            level: self.level - 1,
            x: self.x * 2 + right,
            z: self.z * 2 + down,
        })
    }

    fn away(self, finest: u32, eye: DVec2) -> f64 {
        let low = self.corner(finest);
        let side = DVec2::splat(self.side(finest));
        eye.clamp(low, low + side).distance(eye)
    }
}

impl Orders {
    fn lock(&self) -> MutexGuard<'_, (Vec<TileSpot>, bool)> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn take(&self) -> Option<TileSpot> {
        let mut queue = self.lock();
        loop {
            if queue.1 {
                return None;
            }
            if let Some(spot) = queue.0.pop() {
                return Some(spot);
            }
            queue = self.wake.wait(queue).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

fn work<T>(orders: &Orders, make: &Maker<T>, made: &Sender<(TileSpot, T)>) {
    while let Some(spot) = orders.take() {
        if made.send((spot, make(spot))).is_err() {
            return;
        }
    }
}

impl<H: TileHost> Tiles<H> {
    pub fn new(desc: TileDesc, make: impl Fn(TileSpot) -> H::Tile + Send + Sync + 'static) -> Result<Self> {
        let sound = desc.side > 0
            && (1..=16).contains(&desc.levels)
            && f64::from(desc.reach) >= LEAST_REACH
            && desc.far > 0.0
            && desc.most >= 16;
        if !sound {
            return Err(Error::new("scene.tiles", format!("{desc:?} cannot be used")));
        }
        let make: Arc<Maker<H::Tile>> = Arc::new(make);
        let orders = Arc::new(Orders {
            queue: Mutex::new((Vec::new(), false)),
            wake: Condvar::new(),
        });
        let (sender, made) = channel();
        let start = |index: usize| {
            let (orders, make, sender) = (orders.clone(), make.clone(), sender.clone());
            let named = std::thread::Builder::new().name(format!("tiles {index}"));
            named.spawn(move || work(&orders, &*make, &sender)).ok()
        };
        let threads = (0..desc.threads).filter_map(start).collect();
        Ok(Self {
            desc,
            make,
            orders,
            threads,
            made,
            nodes: HashMap::with_capacity(desc.most),
            wanted: HashSet::new(),
            split: HashSet::new(),
            roots: Vec::new(),
            cover: HashSet::new(),
            planned: None,
        })
    }

    pub fn count(&self) -> usize {
        self.nodes.len()
    }

    pub fn shown(&self) -> impl Iterator<Item = (TileSpot, &H::Kept)> {
        self.nodes.iter().filter_map(|(spot, state)| match state {
            State::Ready { kept, shown: true } => Some((*spot, kept)),
            _ => None,
        })
    }

    pub fn shown_mut(&mut self) -> impl Iterator<Item = (TileSpot, &mut H::Kept)> {
        self.nodes.iter_mut().filter_map(|(spot, state)| match state {
            State::Ready { kept, shown: true } => Some((*spot, kept)),
            _ => None,
        })
    }

    pub fn is_settled(&self) -> bool {
        let shown = |spot| matches!(self.nodes.get(spot), Some(State::Ready { shown: true, .. }));
        self.planned.is_some() && self.wanted.iter().all(shown)
    }

    pub fn follow(&mut self, eye: Place, host: &mut H) -> Result<()> {
        let eye = Origin::default().way(eye);
        let eye = dvec2(eye.x, eye.z);
        while let Ok((spot, tile)) = self.made.try_recv() {
            self.nodes.insert(spot, State::Made(tile));
        }
        let moved = f64::from(self.desc.side) * PLANNED;
        let mut changed = self.planned.is_none_or(|last| last.distance(eye) > moved);
        if changed {
            self.plan(eye);
        }
        if self.threads.is_empty() {
            let next = self.orders.lock().0.pop();
            if let Some(spot) = next {
                self.nodes.insert(spot, State::Made((self.make)(spot)));
            }
        }
        changed |= self.prepare(eye, host)?;
        if changed {
            self.swap(host)?;
        }
        Ok(())
    }

    pub fn finish(&mut self, eye: Place, host: &mut H) -> Result<()> {
        self.follow(eye, host)?;
        while !self.is_settled() {
            if !self.threads.is_empty() {
                std::thread::sleep(Duration::from_millis(1));
            }
            self.follow(eye, host)?;
        }
        Ok(())
    }

    pub fn clear(&mut self, host: &mut H) -> Result<()> {
        self.recall();
        self.planned = None;
        self.wanted.clear();
        self.cover.clear();
        self.swap_to_cover(host)
    }

    fn recall(&mut self) {
        let mut orders = self.orders.lock();
        for spot in orders.0.drain(..) {
            self.nodes.remove(&spot);
        }
    }

    fn plan(&mut self, eye: DVec2) {
        self.planned = Some(eye);
        let mut reach = f64::from(self.desc.reach);
        let room = self.desc.most * 2 / 3;
        self.divide(eye, reach);
        while self.wanted.len() > room && reach > LEAST_REACH {
            reach = (reach * 0.85).max(LEAST_REACH);
            self.divide(eye, reach);
        }
        self.recall();
        let mut missing: Vec<TileSpot> = self.wanted.iter().copied().collect();
        missing.retain(|spot| !self.nodes.contains_key(spot));
        let side = self.desc.side;
        let order = |spot: &TileSpot| spot.away(side, eye) / spot.side(side);
        missing.sort_unstable_by(|one, two| order(one).total_cmp(&order(two)));
        missing.truncate(self.desc.most.saturating_sub(self.nodes.len()));
        missing.reverse();
        for spot in &missing {
            self.nodes.insert(*spot, State::Asked);
        }
        self.orders.lock().0.extend(missing);
        self.orders.wake.notify_all();
    }

    fn divide(&mut self, eye: DVec2, reach: f64) {
        self.wanted.clear();
        self.split.clear();
        self.roots.clear();
        let level = self.desc.levels - 1;
        let far = f64::from(self.desc.far);
        let side = TileSpot { level, x: 0, z: 0 }.side(self.desc.side);
        let [low, high] = [-far, far].map(|way| ((eye + way) / side).floor().as_i64vec2());
        let mut open = Vec::new();
        for z in low.y..=high.y {
            for x in low.x..=high.x {
                let root = TileSpot { level, x, z };
                if root.away(self.desc.side, eye) <= far {
                    self.roots.push(root);
                    open.push(root);
                }
            }
        }
        while let Some(spot) = open.pop() {
            let near = spot.away(self.desc.side, eye) < reach * spot.side(self.desc.side) * 0.5;
            if spot.level > 0 && near {
                self.split.insert(spot);
                open.extend(spot.children());
            } else {
                self.wanted.insert(spot);
            }
        }
    }

    fn prepare(&mut self, eye: DVec2, host: &mut H) -> Result<bool> {
        let mut changed = false;
        for _ in 0..self.desc.per_frame.max(1) {
            let made = self
                .nodes
                .iter()
                .filter(|(_, state)| matches!(state, State::Made(_)));
            let made =
                made.map(|(spot, _)| (*spot, spot.away(self.desc.side, eye) / spot.side(self.desc.side)));
            let Some((spot, _)) = made.min_by(|one, two| one.1.total_cmp(&two.1)) else {
                break;
            };
            if !self.wanted.contains(&spot) {
                self.nodes.remove(&spot);
                continue;
            }
            let Some(State::Made(tile)) = self.nodes.get_mut(&spot) else {
                break;
            };
            let Some(kept) = host.prepare(spot, tile)? else {
                break;
            };
            self.nodes.insert(spot, State::Ready { kept, shown: false });
            changed = true;
        }
        Ok(changed)
    }

    fn is_ready(&self, spot: TileSpot) -> bool {
        matches!(self.nodes.get(&spot), Some(State::Ready { .. }))
    }

    fn covers(&self, spot: TileSpot) -> bool {
        self.is_ready(spot)
            || self.split.contains(&spot) && spot.children().iter().all(|one| self.covers(*one))
    }

    fn choose(&self, spot: TileSpot, chosen: &mut HashSet<TileSpot>) {
        let split = self.split.contains(&spot);
        let ready = self.is_ready(spot);
        if ready && !(split && spot.children().iter().all(|one| self.covers(*one))) {
            chosen.insert(spot);
        } else if split {
            for child in spot.children() {
                self.choose(child, chosen);
            }
        } else {
            self.keep_shown(spot, chosen);
        }
    }

    fn keep_shown(&self, spot: TileSpot, chosen: &mut HashSet<TileSpot>) {
        if let Some(State::Ready { shown: true, .. }) = self.nodes.get(&spot) {
            chosen.insert(spot);
        } else if spot.level > 0 {
            for child in spot.children() {
                self.keep_shown(child, chosen);
            }
        }
    }

    fn swap(&mut self, host: &mut H) -> Result<()> {
        let mut cover = std::mem::take(&mut self.cover);
        cover.clear();
        for root in &self.roots {
            self.choose(*root, &mut cover);
        }
        self.cover = cover;
        self.swap_to_cover(host)
    }

    fn swap_to_cover(&mut self, host: &mut H) -> Result<()> {
        for visible in [true, false] {
            for (spot, state) in &mut self.nodes {
                if let State::Ready { kept, shown } = state
                    && *shown != visible
                    && self.cover.contains(spot) == visible
                {
                    host.show(*spot, kept, visible)?;
                    *shown = visible;
                }
            }
        }
        let (wanted, cover) = (&self.wanted, &self.cover);
        let left = |spot: &TileSpot, state: &mut State<H>| {
            !matches!(state, State::Asked) && !wanted.contains(spot) && !cover.contains(spot)
        };
        for (spot, state) in self.nodes.extract_if(left) {
            if let State::Ready { kept, .. } = state {
                host.release(spot, kept)?;
            }
        }
        Ok(())
    }
}

impl<H: TileHost> Drop for Tiles<H> {
    fn drop(&mut self) {
        self.orders.lock().1 = true;
        self.orders.wake.notify_all();
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}
