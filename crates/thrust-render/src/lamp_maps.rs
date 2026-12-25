use crate::lamp_view::{LampView, Pyramid};
use std::ops::Range;
use thrust_core::bytemuck::{Pod, Zeroable};
use thrust_core::math::{Vec2, Vec3};

pub(crate) const ATLAS: [u32; 2] = [4096, 8192];
pub(crate) const LAMP_LIMIT: usize = 256;
const LARGE: u32 = 1024;
const SMALL: u32 = 512;
const LARGE_TILES: usize = 20;
pub(crate) const TILES: usize = LARGE_TILES + 48;
const CLOSE: f32 = 4.5;
const STILL_CLOSE: f32 = 5.5;
const BORDER: f32 = 4.0;
const NEAREST: f32 = 0.1;
const NARROW: f32 = 0.54;
const CORNER: f32 = 0.956;
const NONE: u32 = u32::MAX;
const REFRESHED: u32 = 4;

#[derive(Clone, Copy, Pod, Zeroable, Debug)]
#[repr(C)]
pub(crate) struct LampShadow {
    pub tiles: [u32; 6],
    near: f32,
    narrow: u32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Sphere {
    pub center: Vec3,
    pub radius: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Shape {
    pub position: Vec3,
    pub direction: Vec3,
    pub up: Vec3,
    pub reach: f32,
    pub clearance: f32,
    pub edge: f32,
    pub spread: f32,
}

#[derive(Clone, Copy, PartialEq)]
struct Place {
    lamp: usize,
    face: usize,
    shape: Shape,
}

#[derive(Clone, Copy)]
struct Tile {
    owner: Option<Place>,
    used: u32,
    ready: bool,
    stale: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct TileDraw {
    pub area: [u32; 4],
    pub view: LampView,
}

pub(crate) struct LampMaps {
    tiles: [Tile; TILES],
    frame: u32,
    pub records: [LampShadow; LAMP_LIMIT],
    pub draws: Vec<TileDraw>,
}

impl Shape {
    fn narrow(&self) -> bool {
        self.edge > NARROW
    }

    fn near(&self) -> f32 {
        let (tan, clearance) = (self.pyramid(0).tan, self.clearance);
        if clearance > 0.0 {
            (clearance / (1.0 + tan.length_squared()).sqrt()).max(0.01)
        } else {
            NEAREST
        }
    }

    fn faces(&self) -> usize {
        if self.narrow() { 1 } else { 6 }
    }

    fn pyramid(&self, face: usize) -> Pyramid {
        let (forward, up, tan) = if self.narrow() {
            (self.direction, self.up, 1.0 / self.spread)
        } else {
            let sign = if face.is_multiple_of(2) { 1.0 } else { -1.0 };
            let axis = [Vec3::X, Vec3::Y, Vec3::Z][face / 2];
            let up = if face / 2 == 1 { Vec3::Z } else { Vec3::Y };
            (axis * sign, up, 1.0)
        };
        Pyramid {
            eye: self.position,
            forward,
            right: forward.cross(up),
            up,
            tan: Vec2::splat(tan),
        }
    }

    fn lights(&self, face: usize) -> bool {
        if self.narrow() || self.edge < -1.0 {
            return true;
        }
        let between = self.pyramid(face).forward.angle_between(self.direction);
        between < self.edge.acos() + CORNER
    }

    fn feels(&self, face: usize, sphere: &Sphere) -> bool {
        let reach = self.reach + sphere.radius;
        self.position.distance_squared(sphere.center) < reach * reach
            && self.pyramid(face).touches(sphere.center, sphere.radius)
    }

    fn view(&self, face: usize, size: u32) -> LampView {
        let size = size as f32;
        let mut pyramid = self.pyramid(face);
        pyramid.tan *= size / (size - BORDER);
        LampView {
            reach: self.reach,
            clearance: self.clearance,
            ..pyramid.view(self.near())
        }
    }
}

impl LampMaps {
    pub fn new() -> Self {
        let tile = Tile {
            owner: None,
            used: 0,
            ready: false,
            stale: false,
        };
        Self {
            tiles: [tile; TILES],
            frame: 1,
            records: [LampShadow::zeroed(); LAMP_LIMIT],
            draws: Vec::with_capacity(TILES),
        }
    }

    pub fn forget(&mut self) {
        self.tiles.iter_mut().for_each(|tile| tile.owner = None);
        self.draws.clear();
    }

    pub fn plan(
        &mut self,
        lamps: impl Iterator<Item = (usize, Shape)> + Clone,
        camera: &Pyramid,
        moves: &[Sphere],
        restless: bool,
    ) {
        self.frame = self.frame.wrapping_add(1).max(1);
        self.draws.clear();
        for tile in &mut self.tiles {
            if let Some(Place { face, shape, .. }) = tile.owner {
                tile.stale |= moves.iter().any(|sphere| shape.feels(face, sphere));
            }
        }
        for narrow in [true, false] {
            for (lamp, shape) in lamps.clone() {
                let Some(record) = self.records.get_mut(lamp).filter(|_| shape.narrow() == narrow) else {
                    continue;
                };
                *record = LampShadow {
                    tiles: [NONE; 6],
                    near: shape.near(),
                    narrow: u32::from(narrow),
                };
                if !camera.touches(shape.position, shape.reach) {
                    continue;
                }
                let distance = shape.position.distance(camera.eye);
                for face in (0..shape.faces()).filter(|face| shape.lights(*face)) {
                    let place = Place { lamp, face, shape };
                    if let Some(tile) = place.claim(&mut self.tiles, self.frame, distance) {
                        record.tiles[face] = tile as u32;
                    }
                }
            }
        }
        if restless {
            self.refresh();
        }
        for urgent in [true, false] {
            for (index, tile) in self.tiles.iter_mut().enumerate() {
                let Some(Place { face, shape, .. }) = tile.owner else {
                    continue;
                };
                if tile.used == self.frame && tile.stale && tile.ready != urgent {
                    let area = area(index);
                    self.draws.push(TileDraw {
                        area,
                        view: shape.view(face, area[2]),
                    });
                    tile.stale = false;
                    tile.ready = true;
                }
            }
        }
        for tile in self.records.iter_mut().flat_map(|record| &mut record.tiles) {
            if self.tiles.get(*tile as usize).is_some_and(|tile| !tile.ready) {
                *tile = NONE;
            }
        }
    }

    fn refresh(&mut self) {
        let turns = TILES as u32 / REFRESHED;
        for (index, tile) in self.tiles.iter_mut().enumerate() {
            tile.stale |= index as u32 % turns == self.frame % turns;
        }
    }
}

impl Place {
    fn claim(self, tiles: &mut [Tile; TILES], frame: u32, distance: f32) -> Option<usize> {
        let (large, small) = (0..LARGE_TILES, LARGE_TILES..TILES);
        let held = self.held(tiles, large.clone());
        let used = held.is_some_and(|index| tiles[index].used == frame.wrapping_sub(1));
        let limit = if used { STILL_CLOSE } else { CLOSE };
        let sharp = self.shape.narrow() || distance < limit;
        let index = sharp
            .then(|| held.or_else(|| oldest(tiles, large, frame)))
            .flatten()
            .or_else(|| self.held(tiles, small.clone()))
            .or_else(|| oldest(tiles, small, frame))?;
        let tile = &mut tiles[index];
        if tile.owner != Some(self) {
            tile.owner = Some(self);
            tile.ready = false;
            tile.stale = true;
        }
        tile.used = frame;
        Some(index)
    }

    fn held(&self, tiles: &[Tile; TILES], mut range: Range<usize>) -> Option<usize> {
        range.find(|index| {
            tiles[*index].owner.is_some_and(|owner| {
                (owner.lamp, owner.face, owner.shape.narrow()) == (self.lamp, self.face, self.shape.narrow())
            })
        })
    }
}

fn oldest(tiles: &[Tile; TILES], range: Range<usize>, frame: u32) -> Option<usize> {
    range
        .filter(|index| tiles[*index].used != frame)
        .min_by_key(|index| (tiles[*index].owner.is_some(), tiles[*index].used))
}

fn area(index: usize) -> [u32; 4] {
    if index < LARGE_TILES {
        let place = index as u32;
        return [place % 4 * LARGE, place / 4 * LARGE, LARGE, LARGE];
    }
    let place = (index - LARGE_TILES) as u32;
    [place % 8 * SMALL, LARGE * 5 + place / 8 * SMALL, SMALL, SMALL]
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAMERA: Pyramid = Pyramid {
        eye: Vec3::ZERO,
        forward: Vec3::NEG_Z,
        right: Vec3::X,
        up: Vec3::Y,
        tan: Vec2::ONE,
    };

    fn ceiling(x: f32) -> Shape {
        Shape {
            position: Vec3::new(x, 1.0, -5.0),
            direction: Vec3::NEG_Y,
            up: Vec3::X,
            reach: 3.0,
            clearance: 0.1,
            edge: 1.4965f32.cos(),
            spread: 0.07,
        }
    }

    fn plan(maps: &mut LampMaps, lamps: &[Shape], moves: &[Sphere]) -> usize {
        maps.plan(lamps.iter().copied().enumerate(), &CAMERA, moves, false);
        maps.draws.len()
    }

    #[test]
    fn a_quiet_room_draws_its_shadows_once() {
        let mut maps = LampMaps::new();
        let lamps = [ceiling(0.0), ceiling(1.0)];
        assert_eq!(plan(&mut maps, &lamps, &[]), 10);
        assert_eq!(maps.records[0].tiles[2], NONE);
        assert_ne!(maps.records[0].tiles[3], NONE);
        assert_eq!(plan(&mut maps, &lamps, &[]), 0);
        assert_ne!(maps.records[1].tiles[3], NONE);
    }

    #[test]
    fn a_moving_thing_renews_only_the_sides_that_see_it() {
        let mut maps = LampMaps::new();
        let lamps = [ceiling(0.0)];
        plan(&mut maps, &lamps, &[]);
        let below = Sphere {
            center: Vec3::new(0.0, -1.0, -5.0),
            radius: 0.2,
        };
        assert_eq!(plan(&mut maps, &lamps, &[below]), 1);
        let far = Sphere {
            center: Vec3::new(0.0, -9.0, -5.0),
            radius: 0.2,
        };
        assert_eq!(plan(&mut maps, &lamps, &[far]), 0);
    }

    #[test]
    fn a_change_out_of_sight_is_drawn_when_the_lamp_is_seen_again() {
        let mut maps = LampMaps::new();
        let below = Sphere {
            center: Vec3::new(0.0, -1.0, -5.0),
            radius: 0.2,
        };
        plan(&mut maps, &[ceiling(0.0)], &[]);
        assert_eq!(plan(&mut maps, &[], &[below]), 0);
        assert_eq!(plan(&mut maps, &[ceiling(0.0)], &[]), 1);
    }

    #[test]
    fn a_moving_torch_takes_one_large_tile() {
        let mut maps = LampMaps::new();
        let torch = |x: f32| Shape {
            edge: 0.454f32.cos(),
            ..ceiling(x)
        };
        assert_eq!(plan(&mut maps, &[torch(0.0)], &[]), 1);
        assert_eq!(plan(&mut maps, &[torch(0.1)], &[]), 1);
        assert_eq!(maps.draws[0].area, [0, 0, LARGE, LARGE]);
    }

    #[test]
    fn lamps_without_a_free_tile_go_without_shadow() {
        let mut maps = LampMaps::new();
        let lamps: Vec<_> = (0..20).map(|index| ceiling(index as f32 * 0.1)).collect();
        assert_eq!(plan(&mut maps, &lamps, &[]), 48);
        assert_eq!(maps.records[19].tiles, [NONE; 6]);
    }

    #[test]
    fn nothing_beyond_the_clearance_is_cut_off() {
        let lamp = ceiling(0.0);
        let corner = Vec3::splat(lamp.clearance / 3f32.sqrt());
        assert!(lamp.near() <= corner.x + 1e-6);
        let bare = Shape {
            clearance: 0.0,
            ..lamp
        };
        assert_eq!(bare.near(), NEAREST);
    }

    #[test]
    fn close_lamps_get_sharper_shadows() {
        let mut maps = LampMaps::new();
        let at = |z: f32| Shape {
            position: Vec3::new(0.0, 1.0, -z),
            ..ceiling(0.0)
        };
        let mut large = |z: f32| {
            maps.plan([(0, at(z))].into_iter(), &CAMERA, &[], false);
            maps.records[0].tiles[3] < LARGE_TILES as u32
        };
        assert_eq!(
            [6.0, 5.0, 4.0, 5.0, 6.0, 5.0].map(&mut large),
            [false, false, true, true, false, false]
        );
    }

    #[test]
    fn tiles_do_not_overlap() {
        let last = area(TILES - 1);
        assert_eq!([last[0] + last[2], last[1] + last[3]], ATLAS);
        assert_eq!(area(LARGE_TILES), [0, LARGE * 5, SMALL, SMALL]);
    }
}
