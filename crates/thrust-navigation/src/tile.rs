use crate::ground::{FREE, Ground};
use crate::raster::NONE;
use crate::scenery::{Hop, Scenery};
use crate::shape::{BLOCKED, Shape, WIDEST};
use thrust_core::math::{IVec2, Vec2, Vec3};

const HEIGHTS: f32 = u16::MAX as f32;
const HOP_REACH: f32 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Poly {
    pub low: [u8; 2],
    pub high: [u8; 2],
    pub heights: [u16; 4],
    pub links: u16,
    pub area: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Link {
    pub to: u16,
    pub side: u8,
    pub low: u8,
    pub high: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Border {
    pub from: u16,
    pub to: u16,
    pub low: u8,
    pub high: u8,
}

#[derive(Default)]
pub(crate) struct Tile {
    pub spot: IVec2,
    pub bottom: f32,
    pub unit: f32,
    pub polys: Box<[Poly]>,
    pub links: Box<[Link]>,
    pub hops: Box<[(u16, Hop)]>,
    pub beside: [u32; 4],
    pub borders: [Box<[Border]>; 4],
}

impl Poly {
    pub fn share(&self, spot: Vec2) -> Vec2 {
        let low = Vec2::from(self.low.map(f32::from));
        let high = Vec2::from(self.high.map(f32::from));
        ((spot - low) / (high - low)).clamp(Vec2::ZERO, Vec2::ONE)
    }
}

impl Tile {
    pub fn height(&self, poly: &Poly, spot: Vec2) -> f32 {
        let share = poly.share(spot);
        let [a, b, c, d] = poly.heights.map(|height| f32::from(height) * self.unit);
        let near = a + (b - a) * share.x;
        let far = c + (d - c) * share.x;
        self.bottom + near + (far - near) * share.y
    }

    pub fn links(&self, poly: usize) -> &[Link] {
        let start = self.polys[poly].links as usize;
        let end = self
            .polys
            .get(poly + 1)
            .map_or(self.links.len(), |next| next.links as usize);
        &self.links[start..end]
    }

    pub fn borders(&self, side: usize, poly: usize) -> &[Border] {
        let list = &self.borders[side];
        let start = list.partition_point(|border| usize::from(border.from) < poly);
        let end = start + list[start..].partition_point(|border| usize::from(border.from) == poly);
        &list[start..end]
    }

    pub fn meet(&self, other: &Self, side: usize, shape: &Shape) -> Box<[Border]> {
        let last = shape.tile as u8;
        let (axis, along) = (side & 1, 1 - (side & 1));
        let ahead = side < 2;
        let edge = |poly: &Poly, ahead: bool| {
            if ahead {
                poly.high[axis] == last
            } else {
                poly.low[axis] == 0
            }
        };
        let spot = |along_edge: f32, ahead: bool| {
            let across = if ahead { f32::from(last) } else { 0.0 };
            let mut spot = Vec2::splat(across);
            spot[along] = along_edge;
            spot
        };
        let mut found = Vec::new();
        for (from, poly) in self
            .polys
            .iter()
            .enumerate()
            .filter(|(_, poly)| edge(poly, ahead))
        {
            for (to, next) in other
                .polys
                .iter()
                .enumerate()
                .filter(|(_, poly)| edge(poly, !ahead))
            {
                let low = poly.low[along].max(next.low[along]);
                let high = poly.high[along].min(next.high[along]);
                if low >= high {
                    continue;
                }
                let gap = |at: u8| {
                    let at = f32::from(at);
                    let here = self.height(poly, spot(at, ahead));
                    (here - other.height(next, spot(at, !ahead))).abs()
                };
                if gap(low).min(gap(high)) <= shape.step * 1.5 {
                    found.push(Border {
                        from: from as u16,
                        to: to as u16,
                        low,
                        high,
                    });
                }
            }
        }
        found.into()
    }

    pub fn memory(&self) -> usize {
        size_of::<Self>()
            + size_of_val(&*self.polys)
            + size_of_val(&*self.links)
            + size_of_val(&*self.hops)
            + self
                .borders
                .iter()
                .map(|list| size_of_val(&**list))
                .sum::<usize>()
    }
}

pub struct Builder {
    ground: Ground,
    patch: Vec<u32>,
    polys: Vec<([f32; 4], Poly)>,
    edges: Vec<(u16, u8, u16, u8)>,
}

impl Builder {
    pub fn new(shape: Shape) -> Self {
        Self {
            ground: Ground::new(shape),
            patch: vec![NONE; (WIDEST * WIDEST) as usize],
            polys: Vec::new(),
            edges: Vec::new(),
        }
    }

    pub(crate) fn tile(&mut self, scenery: &Scenery, spot: IVec2) -> Option<Tile> {
        self.ground.make(scenery, spot);
        self.polys.clear();
        let side = self.ground.shape.tile as usize;
        let margin = self.ground.margin;
        for z in 0..side {
            for x in 0..side {
                for index in self.ground.column(x + margin, z + margin) {
                    let open = &self.ground.opens[index];
                    if open.owner == FREE && open.area != BLOCKED && self.polys.len() < FREE as usize {
                        self.grow(x, z, index);
                    }
                }
            }
        }
        if self.polys.is_empty() {
            return None;
        }
        let links = self.join();
        let heights = self.polys.iter().flat_map(|(heights, _)| heights);
        let (bottom, top) = heights.fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), height| {
            (low.min(*height), high.max(*height))
        });
        let unit = (top - bottom).max(1e-3) / HEIGHTS;
        let polys = self.polys.iter().map(|(heights, poly)| Poly {
            heights: heights.map(|height| ((height - bottom) / unit).round() as u16),
            ..*poly
        });
        let mut tile = Tile {
            spot,
            bottom,
            unit,
            polys: polys.collect(),
            links,
            beside: [NONE; 4],
            ..Tile::default()
        };
        tile.hops = self.hops(scenery, &tile);
        Some(tile)
    }

    fn hops(&self, scenery: &Scenery, tile: &Tile) -> Box<[(u16, Hop)]> {
        let shape = &self.ground.shape;
        let corner = shape.corner(tile.spot);
        let mut hops = Vec::new();
        scenery.hops(tile.spot, |hop| {
            let here: Vec3 = (hop.here - corner).as_vec3();
            let spot = Vec2::new(here.x, here.z) / shape.cell;
            let away = |poly: &Poly| {
                let low = Vec2::from(poly.low.map(f32::from));
                let high = Vec2::from(poly.high.map(f32::from));
                let flat = (spot.clamp(low, high) - spot).length() * shape.cell;
                flat + (tile.height(poly, spot) - here.y).abs()
            };
            let polys = tile.polys.iter().enumerate();
            let near = polys.min_by(|a, b| away(a.1).total_cmp(&away(b.1)));
            if let Some((poly, _)) = near.filter(|(_, poly)| away(poly) <= HOP_REACH + shape.step) {
                hops.push((poly as u16, *hop));
            }
        });
        hops.into()
    }

    fn grow(&mut self, x: usize, z: usize, first: usize) {
        let side = self.ground.shape.tile as usize;
        self.patch[0] = first as u32;
        let (mut width, mut depth) = (1, 1);
        let (mut wider, mut deeper) = (true, true);
        while wider || deeper {
            if wider {
                wider = x + width < side && self.extend([width, depth], 0);
                width += usize::from(wider);
            }
            if deeper {
                deeper = z + depth < side && self.extend([width, depth], 1);
                depth += usize::from(deeper);
            }
        }
        let owner = self.polys.len() as u16;
        for row in 0..depth {
            for cell in &self.patch[row * WIDEST as usize..][..width] {
                self.ground.opens[*cell as usize].owner = owner;
            }
        }
        let poly = Poly {
            low: [x as u8, z as u8],
            high: [(x + width) as u8, (z + depth) as u8],
            heights: [0; 4],
            links: 0,
            area: self.ground.opens[first].area,
        };
        self.polys.push((self.corners(width, depth), poly));
    }

    fn floor(&self, x: usize, z: usize) -> f32 {
        let cell = self.patch[z * WIDEST as usize + x];
        self.ground.opens[cell as usize].floor
    }

    fn corners(&self, width: usize, depth: usize) -> [f32; 4] {
        let (x, z) = (width - 1, depth - 1);
        [
            self.floor(0, 0),
            self.floor(x, 0),
            self.floor(0, z),
            self.floor(x, z),
        ]
    }

    fn extend(&mut self, size: [usize; 2], axis: usize) -> bool {
        let stride = [1, WIDEST as usize];
        let area = self.ground.opens[self.patch[0] as usize].area;
        let start = size[axis] * stride[axis];
        let across = stride[1 - axis];
        for step in 0..size[1 - axis] {
            let at = start + step * across;
            let from = self.patch[at - stride[axis]] as usize;
            let next = self.ground.opens[from].links[axis];
            if next == NONE {
                return false;
            }
            let open = &self.ground.opens[next as usize];
            let beside = step > 0 && {
                let before = self.patch[at - across] as usize;
                self.ground.opens[before].links[1 - axis] != next
            };
            if beside || open.owner != FREE || open.area != area {
                return false;
            }
            self.patch[at] = next;
        }
        let mut size = size;
        size[axis] += 1;
        self.fits(size)
    }

    fn fits(&self, [width, depth]: [usize; 2]) -> bool {
        let most = self.ground.shape.step * 0.5;
        let [a, b, c, d] = self.corners(width, depth);
        let spread = [a, b, c, d];
        let flat = spread.iter().all(|height| *height == a);
        let share = |at: usize, count: usize| at as f32 / (count.max(2) - 1) as f32;
        (0..depth).all(|z| {
            let far = share(z, depth);
            let (left, right) = (a + (c - a) * far, b + (d - b) * far);
            (0..width).all(|x| {
                let height = if flat {
                    a
                } else {
                    left + (right - left) * share(x, width)
                };
                (self.floor(x, z) - height).abs() <= most
            })
        })
    }

    fn join(&mut self) -> Box<[Link]> {
        let margin = self.ground.margin;
        let side = self.ground.shape.tile as usize;
        self.edges.clear();
        for z in 0..side {
            for x in 0..side {
                for index in self.ground.column(x + margin, z + margin) {
                    let open = self.ground.opens[index];
                    if open.owner == FREE {
                        continue;
                    }
                    for (way, at) in [(0, z), (1, x)] {
                        let Some(next) = self.ground.opens.get(open.links[way] as usize) else {
                            continue;
                        };
                        if next.owner != FREE && next.owner != open.owner {
                            self.edges.push((open.owner, way as u8, next.owner, at as u8));
                            self.edges.push((next.owner, way as u8 + 2, open.owner, at as u8));
                        }
                    }
                }
            }
        }
        self.edges.sort_unstable();
        let mut links: Vec<Link> = Vec::new();
        let mut last = None;
        let mut owner = 0;
        for (from, side, to, at) in &self.edges {
            while owner <= usize::from(*from) {
                self.polys[owner].1.links = links.len() as u16;
                owner += 1;
            }
            match links.last_mut() {
                Some(link) if last == Some((*from, *side, *to)) && link.high == *at => link.high += 1,
                _ => links.push(Link {
                    to: *to,
                    side: *side,
                    low: *at,
                    high: *at + 1,
                }),
            }
            last = Some((*from, *side, *to));
        }
        for (_, poly) in &mut self.polys[owner..] {
            poly.links = links.len() as u16;
        }
        links.into()
    }
}
