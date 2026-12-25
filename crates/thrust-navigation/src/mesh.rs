use crate::raster::NONE;
use crate::scenery::{Hop, Scenery};
use crate::shape::{Shape, moved};
use crate::tile::{Builder, Tile};
use std::collections::HashMap;
use thrust_core::math::{DVec3, IVec2, Vec2, Vec3, vec3};
use thrust_core::world::Shift;
use thrust_core::{Error, Result, parallel};

const BATCH: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PolyId {
    pub(crate) slot: u32,
    pub(crate) age: u16,
    pub(crate) poly: u16,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub poly: PolyId,
    pub place: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub low: Vec2,
    pub high: Vec2,
    pub heights: [f32; 4],
    pub area: u8,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Portal {
    pub to: PolyId,
    pub side: usize,
    pub low: f32,
    pub high: f32,
}

struct Slot {
    age: u16,
    tile: Option<Box<Tile>>,
}

pub struct Mesh {
    shape: Shape,
    most: usize,
    base: DVec3,
    slots: Vec<Slot>,
    free: Vec<u32>,
    index: HashMap<IVec2, u32>,
    version: u32,
}

pub(crate) fn flat(place: Vec3) -> Vec2 {
    Vec2::new(place.x, place.z)
}

impl Rect {
    pub fn height(&self, spot: Vec2) -> f32 {
        let share = ((spot - self.low) / (self.high - self.low)).clamp(Vec2::ZERO, Vec2::ONE);
        let [a, b, c, d] = self.heights;
        let near = a + (b - a) * share.x;
        let far = c + (d - c) * share.x;
        near + (far - near) * share.y
    }

    pub fn closest(&self, place: Vec3) -> Vec3 {
        let spot = flat(place).clamp(self.low, self.high);
        vec3(spot.x, self.height(spot), spot.y)
    }

    pub(crate) fn edge(&self, side: usize) -> f32 {
        if side < 2 {
            self.high[side]
        } else {
            self.low[side - 2]
        }
    }
}

impl Mesh {
    pub fn new(shape: Shape, most_tiles: usize) -> Result<Self> {
        if !shape.valid() {
            return Err(Error::new(
                "navigation.shape",
                format!("{shape:?} is out of range"),
            ));
        }
        Ok(Self {
            shape,
            most: most_tiles,
            base: DVec3::ZERO,
            slots: Vec::new(),
            free: Vec::new(),
            index: HashMap::new(),
            version: 0,
        })
    }

    pub fn shape(&self) -> &Shape {
        &self.shape
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn shift(&mut self, shift: Shift) {
        moved(&mut self.base, shift);
    }

    pub fn build(&mut self, scenery: &mut Scenery) -> Result<()> {
        self.check(scenery)?;
        let spots: Vec<IVec2> = std::iter::from_fn(|| scenery.next_change()).collect();
        let batches: Vec<&[IVec2]> = spots.chunks(BATCH).collect();
        let still = &*scenery;
        let shape = self.shape;
        let made = parallel::map(&batches, |batch| {
            let mut builder = Builder::new(shape);
            let tiles = batch.iter().map(|spot| builder.tile(still, *spot));
            Ok(tiles.collect::<Vec<_>>())
        })?;
        let tiles = spots.iter().zip(made.into_iter().flatten());
        tiles
            .into_iter()
            .try_for_each(|(spot, tile)| self.set(*spot, tile))
    }

    pub fn refresh(&mut self, scenery: &mut Scenery, builder: &mut Builder, most: usize) -> Result<usize> {
        self.check(scenery)?;
        for done in 0..most {
            let Some(spot) = scenery.next_change() else {
                return Ok(done);
            };
            let tile = builder.tile(scenery, spot);
            self.set(spot, tile)?;
        }
        Ok(most)
    }

    fn check(&self, scenery: &Scenery) -> Result<()> {
        if *scenery.shape() != self.shape || scenery.base() != self.base {
            let text = "scenery and mesh differ in shape or origin";
            return Err(Error::new("navigation.scenery", text));
        }
        Ok(())
    }

    fn set(&mut self, spot: IVec2, tile: Option<Tile>) -> Result<()> {
        let old = self.index.remove(&spot);
        if let Some(old) = old {
            let slot = &mut self.slots[old as usize];
            slot.tile = None;
            slot.age = slot.age.wrapping_add(1);
            self.free.push(old);
        }
        if old.is_some() || tile.is_some() {
            self.version = self.version.wrapping_add(1);
        }
        let ways = crate::ground::WAYS.map(|(x, z)| self.index.get(&(spot + IVec2::new(x, z))).copied());
        let Some(mut tile) = tile else {
            for (side, beside) in ways.into_iter().enumerate() {
                if let Some(other) = beside.and_then(|slot| self.slots[slot as usize].tile.as_mut()) {
                    other.beside[(side + 2) & 3] = NONE;
                    other.borders[(side + 2) & 3] = Box::default();
                }
            }
            return Ok(());
        };
        if self.index.len() >= self.most {
            return Err(Error::new(
                "navigation.tiles",
                format!("more than {} tiles", self.most),
            ));
        }
        let slot = self.free.pop().unwrap_or(self.slots.len() as u32);
        if slot as usize == self.slots.len() {
            self.slots.push(Slot { age: 0, tile: None });
        }
        for (side, beside) in ways.into_iter().enumerate() {
            let Some(beside) = beside else {
                continue;
            };
            if let Some(other) = &mut self.slots[beside as usize].tile {
                let back = (side + 2) & 3;
                tile.beside[side] = beside;
                tile.borders[side] = tile.meet(other, side, &self.shape);
                other.beside[back] = slot;
                other.borders[back] = other.meet(&tile, back, &self.shape);
            }
        }
        self.slots[slot as usize].tile = Some(Box::new(tile));
        self.index.insert(spot, slot);
        Ok(())
    }

    pub fn memory(&self) -> usize {
        let tiles = self.slots.iter().filter_map(|slot| slot.tile.as_ref());
        self.slots.capacity() * size_of::<Slot>()
            + self.index.capacity() * 13
            + tiles.map(|tile| tile.memory()).sum::<usize>()
    }

    pub fn tiles(&self) -> usize {
        self.index.len()
    }

    pub fn rects(&self) -> impl Iterator<Item = (PolyId, Rect)> {
        self.slots.iter().enumerate().flat_map(move |(slot, _)| {
            let polys = 0..self.tile(slot as u32).map_or(0, |tile| tile.polys.len());
            polys.filter_map(move |poly| {
                let id = self.id(slot as u32, poly as u16);
                self.rect(id).map(|rect| (id, rect))
            })
        })
    }

    fn tile(&self, slot: u32) -> Option<&Tile> {
        self.slots.get(slot as usize)?.tile.as_deref()
    }

    fn id(&self, slot: u32, poly: u16) -> PolyId {
        PolyId {
            slot,
            age: self.slots[slot as usize].age,
            poly,
        }
    }

    pub(crate) fn tile_of(&self, id: PolyId) -> Option<&Tile> {
        let slot = self.slots.get(id.slot as usize)?;
        slot.tile.as_deref().filter(|_| slot.age == id.age)
    }

    pub fn holds(&self, id: PolyId) -> bool {
        self.tile_of(id).is_some()
    }

    fn line(&self, tile: i32, cell: u8, axis: usize) -> f32 {
        let cells = i64::from(tile) * i64::from(self.shape.tile) + i64::from(cell);
        let base = if axis == 0 { self.base.x } else { self.base.z };
        (cells as f64 * f64::from(self.shape.cell) - base) as f32
    }

    pub fn rect(&self, id: PolyId) -> Option<Rect> {
        let tile = self.tile_of(id)?;
        let poly = tile.polys.get(usize::from(id.poly))?;
        let corner = |cells: [u8; 2]| {
            let [x, z] = cells;
            Vec2::new(self.line(tile.spot.x, x, 0), self.line(tile.spot.y, z, 1))
        };
        let bottom = (f64::from(tile.bottom) - self.base.y) as f32;
        Some(Rect {
            low: corner(poly.low),
            high: corner(poly.high),
            heights: poly.heights.map(|height| bottom + f32::from(height) * tile.unit),
            area: poly.area,
        })
    }

    pub(crate) fn area(&self, id: PolyId) -> u8 {
        let poly = self
            .tile_of(id)
            .and_then(|tile| tile.polys.get(usize::from(id.poly)));
        poly.map_or(crate::shape::BLOCKED, |poly| poly.area)
    }

    pub(crate) fn portals(&self, id: PolyId, mut visit: impl FnMut(Portal) -> bool) {
        let Some(tile) = self.tile_of(id) else {
            return;
        };
        let poly = usize::from(id.poly);
        let portal = |slot: u32, to: u16, side: usize, low: u8, high: u8| {
            let along = 1 - (side & 1);
            let spot = if along == 0 { tile.spot.x } else { tile.spot.y };
            Portal {
                to: self.id(slot, to),
                side,
                low: self.line(spot, low, along),
                high: self.line(spot, high, along),
            }
        };
        for link in tile.links(poly) {
            if !visit(portal(
                id.slot,
                link.to,
                usize::from(link.side),
                link.low,
                link.high,
            )) {
                return;
            }
        }
        let shape = &tile.polys[poly];
        let last = self.shape.tile as u8;
        let touches = [
            shape.high[0] == last,
            shape.high[1] == last,
            shape.low[0] == 0,
            shape.low[1] == 0,
        ];
        for side in (0..4).filter(|side| touches[*side] && tile.beside[*side] != NONE) {
            for border in tile.borders(side, poly) {
                if !visit(portal(
                    tile.beside[side],
                    border.to,
                    side,
                    border.low,
                    border.high,
                )) {
                    return;
                }
            }
        }
    }

    pub(crate) fn hops(&self, id: PolyId) -> impl Iterator<Item = &Hop> {
        let hops = self.tile_of(id).into_iter().flat_map(|tile| tile.hops.iter());
        hops.filter(move |(poly, _)| *poly == id.poly).map(|(_, hop)| hop)
    }

    pub(crate) fn local(&self, home: DVec3) -> Vec3 {
        (home - self.base).as_vec3()
    }

    pub fn nearest(&self, place: Vec3, reach: Vec3) -> Option<Spot> {
        let home = place.as_dvec3() + self.base;
        let low = self.shape.tile_of(home - reach.as_dvec3());
        let high = self.shape.tile_of(home + reach.as_dvec3());
        let mut best = f32::INFINITY;
        let mut found = None;
        for z in low.y..=high.y {
            for x in low.x..=high.x {
                let Some(slot) = self.index.get(&IVec2::new(x, z)) else {
                    continue;
                };
                let Some(tile) = self.tile(*slot) else {
                    continue;
                };
                let corner = self.local(self.shape.corner(tile.spot));
                let spot = (flat(place) - flat(corner)) / self.shape.cell;
                for (index, poly) in tile.polys.iter().enumerate() {
                    let low = Vec2::from(poly.low.map(f32::from));
                    let high = Vec2::from(poly.high.map(f32::from));
                    let near = spot.clamp(low, high);
                    let way = (near - spot) * self.shape.cell;
                    if way.length_squared() >= best || way.x.abs() > reach.x || way.y.abs() > reach.z {
                        continue;
                    }
                    let height = tile.height(poly, near) + corner.y;
                    let rise = height - place.y;
                    let away = way.length_squared() + rise * rise;
                    if away < best && rise.abs() <= reach.y {
                        best = away;
                        found = Some(Spot {
                            poly: self.id(*slot, index as u16),
                            place: vec3(place.x + way.x, height, place.z + way.y),
                        });
                    }
                }
            }
        }
        found
    }
}
