use crate::shape::{BLOCKED, Shape, moved};
use std::collections::BTreeSet;
use thrust_core::QuickMap;
use thrust_core::math::{DVec3, IVec2, Mat3, Vec2, Vec3, vec3};
use thrust_core::world::Shift;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemId {
    slot: u32,
    age: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Jump {
    pub from: Vec3,
    pub to: Vec3,
    pub both_ways: bool,
    pub cost: f32,
    pub kind: u32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Hop {
    pub here: DVec3,
    pub there: DVec3,
    pub leaves: bool,
    pub enters: bool,
    pub cost: f32,
    pub kind: u32,
}

struct Triangles {
    first: IVec2,
    size: IVec2,
    points: Vec<Vec3>,
    corners: Vec<[u32; 3]>,
    starts: Vec<u32>,
    lists: Vec<u32>,
    area: u8,
    closed: bool,
}

struct Volume {
    center: DVec3,
    half: Vec3,
    turn: Vec2,
    area: u8,
}

enum Item {
    Triangles(Triangles),
    Volume(Volume),
    Jump([Hop; 2]),
}

#[derive(Clone, Copy)]
pub(crate) struct Block {
    pub center: Vec3,
    pub half: Vec3,
    pub turn: Vec2,
    pub area: u8,
}

impl Block {
    pub fn holds(&self, point: Vec2) -> bool {
        let way = point - Vec2::new(self.center.x, self.center.z);
        let across = way.x * self.turn.y - way.y * self.turn.x;
        let along = way.x * self.turn.x + way.y * self.turn.y;
        across.abs() <= self.half.x && along.abs() <= self.half.z
    }
}

struct Slot {
    age: u32,
    item: Option<Item>,
    tiles: Vec<IVec2>,
}

pub struct Scenery {
    shape: Shape,
    base: DVec3,
    slots: Vec<Slot>,
    free: Vec<u32>,
    tiles: QuickMap<IVec2, Vec<u32>>,
    changed: BTreeSet<(i32, i32)>,
}

impl Scenery {
    pub fn new(shape: Shape) -> Self {
        Self {
            shape,
            base: DVec3::ZERO,
            slots: Vec::new(),
            free: Vec::new(),
            tiles: QuickMap::default(),
            changed: BTreeSet::new(),
        }
    }

    pub fn shape(&self) -> &Shape {
        &self.shape
    }

    pub(crate) fn base(&self) -> DVec3 {
        self.base
    }

    pub fn shift(&mut self, shift: Shift) {
        moved(&mut self.base, shift);
    }

    pub fn changes(&self) -> usize {
        self.changed.len()
    }

    pub(crate) fn next_change(&mut self) -> Option<IVec2> {
        self.changed.pop_first().map(|(z, x)| IVec2::new(x, z))
    }

    pub fn triangle_count(&self) -> usize {
        let items = self.slots.iter().map(|slot| match &slot.item {
            Some(Item::Triangles(mesh)) => mesh.corners.len(),
            _ => 0,
        });
        items.sum()
    }

    pub fn memory(&self) -> usize {
        let items = self.slots.iter().map(|slot| {
            let content = match &slot.item {
                Some(Item::Triangles(mesh)) => {
                    mesh.points.capacity() * 12
                        + mesh.corners.capacity() * 12
                        + (mesh.starts.capacity() + mesh.lists.capacity()) * 4
                }
                _ => 0,
            };
            size_of::<Slot>() + content + slot.tiles.capacity() * 8
        });
        let lists = self.tiles.values().map(|list| list.capacity() * 4 + 40);
        items.sum::<usize>() + lists.sum::<usize>()
    }

    pub fn add(&mut self, points: &[Vec3], triangles: &[[u32; 3]], area: u8) -> ItemId {
        let used = triangles
            .iter()
            .filter(|corners| corners.iter().all(|corner| (*corner as usize) < points.len()));
        let corners: Vec<[u32; 3]> = used.copied().collect();
        let closed = closed(points, &corners);
        let margin = Vec3::splat(self.shape.margin() as f32 * self.shape.cell);
        let bounds = |corners: &mut dyn Iterator<Item = Vec3>| {
            corners.fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(low, high), point| {
                (low.min(point), high.max(point))
            })
        };
        let place = |corner: &u32| points[*corner as usize];
        let (low, high) = bounds(&mut corners.iter().flatten().map(place));
        if corners.is_empty() || !(low.is_finite() && high.is_finite()) {
            return self.insert(Item::Volume(Volume::none()), Vec::new());
        }
        let shape = self.shape;
        let base = self.base;
        let tile = move |point: Vec3| shape.tile_of(point.as_dvec3() + base);
        let first = tile(low - margin);
        let size = tile(high + margin) - first + 1;
        let cells = |corners: &[u32; 3]| {
            let (low, high) = bounds(&mut corners.iter().map(place));
            let (low, high) = (tile(low - margin) - first, tile(high + margin) - first);
            (low.y..=high.y).flat_map(move |z| (low.x..=high.x).map(move |x| (z * size.x + x) as usize))
        };
        let mut starts = vec![0u32; (size.x * size.y) as usize + 1];
        for cell in corners.iter().flat_map(cells) {
            starts[cell] += 1;
        }
        let mut total = 0;
        for start in &mut starts {
            total += *start;
            *start = total;
        }
        let mut lists = vec![0; total as usize];
        for (index, triangle) in corners.iter().enumerate().rev() {
            for cell in cells(triangle) {
                starts[cell] -= 1;
                lists[starts[cell] as usize] = index as u32;
            }
        }
        let offset = self.base - self.shape.corner(first);
        let points = points.iter().map(|point| (point.as_dvec3() + offset).as_vec3());
        let touched = (0..size.y).flat_map(|z| (0..size.x).map(move |x| IVec2::new(x, z)));
        let touched = touched.filter(|tile| {
            let cell = (tile.y * size.x + tile.x) as usize;
            starts[cell] < starts[cell + 1]
        });
        let tiles = touched.map(|tile| tile + first).collect();
        let mesh = Triangles {
            first,
            size,
            points: points.collect(),
            corners,
            starts,
            lists,
            area,
            closed,
        };
        self.insert(Item::Triangles(mesh), tiles)
    }

    pub fn add_box(&mut self, center: Vec3, half: Vec3, yaw: f32, area: u8) -> ItemId {
        let volume = Volume {
            center: center.as_dvec3() + self.base,
            half,
            turn: Vec2::from_angle(std::f32::consts::FRAC_PI_2 - yaw),
            area,
        };
        let reach = (Mat3::from_rotation_y(yaw).abs() * half).as_dvec3()
            + f64::from(self.shape.cell) * self.shape.margin() as f64;
        let low = self.shape.tile_of(volume.center - reach);
        let high = self.shape.tile_of(volume.center + reach);
        let tiles = (low.y..=high.y).flat_map(|z| (low.x..=high.x).map(move |x| IVec2::new(x, z)));
        self.insert(Item::Volume(volume), tiles.collect())
    }

    pub fn add_jump(&mut self, jump: Jump) -> ItemId {
        let [from, to] = [jump.from, jump.to].map(|place| place.as_dvec3() + self.base);
        let hop = |here, there, leaves, enters| Hop {
            here,
            there,
            leaves,
            enters,
            cost: jump.cost,
            kind: jump.kind,
        };
        let hops = [
            hop(from, to, true, jump.both_ways),
            hop(to, from, jump.both_ways, true),
        ];
        let mut tiles = vec![self.shape.tile_of(from), self.shape.tile_of(to)];
        tiles.dedup();
        self.insert(Item::Jump(hops), tiles)
    }

    fn insert(&mut self, item: Item, tiles: Vec<IVec2>) -> ItemId {
        let slot = self.free.pop().unwrap_or(self.slots.len() as u32);
        if slot as usize == self.slots.len() {
            self.slots.push(Slot {
                age: 0,
                item: None,
                tiles: Vec::new(),
            });
        }
        for tile in &tiles {
            self.tiles.entry(*tile).or_default().push(slot);
            self.changed.insert((tile.y, tile.x));
        }
        let place = &mut self.slots[slot as usize];
        place.item = Some(item);
        place.tiles = tiles;
        ItemId { slot, age: place.age }
    }

    pub fn remove(&mut self, id: ItemId) -> bool {
        let Some(slot) = self.slots.get_mut(id.slot as usize) else {
            return false;
        };
        if slot.age != id.age || slot.item.take().is_none() {
            return false;
        }
        slot.age += 1;
        for tile in std::mem::take(&mut slot.tiles) {
            if let Some(list) = self.tiles.get_mut(&tile) {
                list.retain(|item| *item != id.slot);
                if list.is_empty() {
                    self.tiles.remove(&tile);
                }
            }
            self.changed.insert((tile.y, tile.x));
        }
        self.free.push(id.slot);
        true
    }

    fn items(&self, tile: IVec2) -> impl Iterator<Item = &Item> {
        let list = self.tiles.get(&tile).into_iter().flatten();
        list.filter_map(|slot| self.slots[*slot as usize].item.as_ref())
    }

    pub(crate) fn triangles(&self, tile: IVec2, mut visit: impl FnMut([Vec3; 3], u8, bool)) {
        for item in self.items(tile) {
            let Item::Triangles(mesh) = item else {
                continue;
            };
            let spot = tile - mesh.first;
            let cell = (spot.y * mesh.size.x + spot.x) as usize;
            let offset = self.shape.corner(-spot).as_vec3();
            for triangle in &mesh.lists[mesh.starts[cell] as usize..mesh.starts[cell + 1] as usize] {
                let corners = mesh.corners[*triangle as usize];
                let corners = corners.map(|corner| mesh.points[corner as usize] + offset);
                visit(corners, mesh.area, mesh.closed);
            }
        }
    }

    pub(crate) fn blocks(&self, tile: IVec2, mut visit: impl FnMut(Block)) {
        let corner = self.shape.corner(tile);
        for item in self.items(tile) {
            if let Item::Volume(volume) = item {
                visit(Block {
                    center: (volume.center - corner).as_vec3(),
                    half: volume.half,
                    turn: volume.turn,
                    area: volume.area,
                });
            }
        }
    }

    pub(crate) fn hops(&self, tile: IVec2, mut visit: impl FnMut(&Hop)) {
        for item in self.items(tile) {
            if let Item::Jump(hops) = item {
                let here = hops.iter().filter(|hop| self.shape.tile_of(hop.here) == tile);
                here.for_each(&mut visit);
            }
        }
    }
}

fn closed(points: &[Vec3], corners: &[[u32; 3]]) -> bool {
    let mut order: Vec<([u32; 3], u32)> = points
        .iter()
        .zip(0..)
        .map(|(point, index)| ((*point + 0.0).to_array().map(f32::to_bits), index))
        .collect();
    order.sort_unstable();
    let mut same = vec![0; points.len()];
    let mut first = 0;
    for (at, (place, index)) in order.iter().enumerate() {
        if order[first].0 != *place {
            first = at;
        }
        same[*index as usize] = order[first].1;
    }
    let mut edges = Vec::with_capacity(corners.len() * 3);
    for triangle in corners {
        let [a, b, c] = triangle.map(|corner| same[corner as usize]);
        if a != b && b != c && c != a {
            edges.extend([(a, b), (b, c), (c, a)].map(|(a, b)| (a.min(b), a.max(b), a < b)));
        }
    }
    edges.sort_unstable();
    let pairs = edges.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1));
    let mut pairs = pairs.map(|pair| 2 * pair.iter().filter(|edge| edge.2).count() == pair.len());
    pairs.all(|even| even)
}

impl Volume {
    fn none() -> Self {
        Self {
            center: DVec3::ZERO,
            half: vec3(-1.0, -1.0, -1.0),
            turn: Vec2::X,
            area: BLOCKED,
        }
    }
}
