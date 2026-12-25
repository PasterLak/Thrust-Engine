use crate::raster::{Columns, NONE};
use crate::scenery::Scenery;
use crate::shape::{AREAS, BLOCKED, Shape};
use thrust_core::math::{IVec2, Vec2, Vec3, vec3};

pub(crate) const WAYS: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
pub(crate) const FREE: u16 = u16::MAX;
const FAR: i16 = 1000;

#[derive(Clone, Copy)]
pub(crate) struct Open {
    pub floor: f32,
    pub ceiling: f32,
    pub links: [u32; 4],
    pub wall: [i16; 2],
    pub area: u8,
    pub owner: u16,
}

pub(crate) struct Ground {
    pub shape: Shape,
    pub margin: usize,
    pub side: usize,
    pub starts: Vec<u32>,
    pub opens: Vec<Open>,
    columns: Columns,
}

impl Ground {
    pub fn new(shape: Shape) -> Self {
        let margin = shape.margin();
        let side = shape.tile as usize + 2 * margin;
        Self {
            shape,
            margin,
            side,
            starts: vec![0; side * side + 1],
            opens: Vec::new(),
            columns: Columns::new(side, shape.cell * 0.5),
        }
    }

    pub fn column(&self, x: usize, z: usize) -> std::ops::Range<usize> {
        let cell = z * self.side + x;
        self.starts[cell] as usize..self.starts[cell + 1] as usize
    }

    pub fn make(&mut self, scenery: &Scenery, tile: IVec2) {
        self.columns.clear();
        let scale = vec3(1.0 / self.shape.cell, 1.0, 1.0 / self.shape.cell);
        let offset = vec3(self.margin as f32, 0.0, self.margin as f32);
        let steepest = self.shape.slope.cos();
        let columns = &mut self.columns;
        scenery.triangles(tile, |corners, area, closed| {
            let [a, b, c] = corners;
            let normal = (b - a).cross(c - a);
            let flat = normal.y >= steepest * normal.length() && normal.y > 0.0;
            let area = if flat && usize::from(area) < AREAS {
                area
            } else {
                BLOCKED
            };
            columns.draw(
                corners.map(|corner| corner * scale + offset),
                area,
                closed && normal.y > 0.0,
            );
        });
        self.open();
        self.fill_boxes(scenery, tile, true);
        self.connect();
        self.measure_walls();
        let near = self.shape.radius / self.shape.cell + 0.5 - 1e-3;
        for open in &mut self.opens {
            let [x, z] = open.wall.map(|cells| f32::from(cells.abs()));
            if x.max(z) < near {
                open.area = BLOCKED;
            }
        }
        self.fill_boxes(scenery, tile, false);
    }

    fn open(&mut self) {
        self.opens.clear();
        let Shape { step, height, .. } = self.shape;
        for (column, head) in self.columns.heads.iter().enumerate() {
            self.starts[column] = self.opens.len() as u32;
            let mut here = *head;
            let mut below = (f32::NEG_INFINITY, BLOCKED);
            while here != NONE {
                let span = self.columns.spans[here as usize];
                let low = span.area == BLOCKED && span.top - below.0 <= step;
                let area = if low { below.1 } else { span.area };
                below = (span.top, span.area);
                here = span.next;
                let above = self.columns.spans.get(here as usize);
                let ceiling = above.map_or(f32::INFINITY, |above| above.bottom);
                let inside = above.is_some_and(|above| above.lid);
                if area != BLOCKED && !inside && ceiling - span.top >= height {
                    self.opens.push(Open {
                        floor: span.top,
                        ceiling,
                        links: [NONE; 4],
                        wall: [FAR; 2],
                        area,
                        owner: FREE,
                    });
                }
            }
        }
        self.starts[self.side * self.side] = self.opens.len() as u32;
    }

    fn fill_boxes(&mut self, scenery: &Scenery, tile: IVec2, closing: bool) {
        let Shape { cell, height, .. } = self.shape;
        let last = self.side as f32 - 1.0;
        scenery.blocks(tile, |block| {
            if (block.area == BLOCKED) != closing || usize::from(block.area) >= AREAS {
                return;
            }
            let reach = Vec2::new(block.half.x, block.half.z).length();
            let spot = |at: f32| (at / cell + self.margin as f32).clamp(0.0, last) as usize;
            let (low, high) = (
                block.center - Vec3::splat(reach),
                block.center + Vec3::splat(reach),
            );
            let (bottom, top) = (block.center.y - block.half.y, block.center.y + block.half.y);
            for z in spot(low.z)..=spot(high.z) {
                for x in spot(low.x)..=spot(high.x) {
                    let middle = Vec2::new(x as f32, z as f32) - self.margin as f32 + 0.5;
                    if !block.holds(middle * cell) {
                        continue;
                    }
                    let column = z * self.side + x;
                    for open in
                        &mut self.opens[self.starts[column] as usize..self.starts[column + 1] as usize]
                    {
                        if open.floor <= top && open.floor + height >= bottom && open.area != BLOCKED {
                            open.area = block.area;
                        }
                    }
                }
            }
        });
    }

    fn connect(&mut self) {
        let Shape { step, height, .. } = self.shape;
        for z in 0..self.side {
            for x in 0..self.side {
                for index in self.column(x, z) {
                    let open = self.opens[index];
                    if open.area == BLOCKED {
                        continue;
                    }
                    for (way, (dx, dz)) in WAYS.into_iter().take(2).enumerate() {
                        let (x, z) = (x + dx as usize, z + dz as usize);
                        if x >= self.side || z >= self.side {
                            continue;
                        }
                        let fits = |other: &usize| {
                            let other = &self.opens[*other];
                            other.area != BLOCKED
                                && (other.floor - open.floor).abs() <= step
                                && other.ceiling.min(open.ceiling) - other.floor.max(open.floor) >= height
                        };
                        let found = self.column(x, z).find(fits);
                        if let Some(other) = found {
                            self.opens[index].links[way] = other as u32;
                            self.opens[other].links[way + 2] = index as u32;
                        }
                    }
                }
            }
        }
    }

    fn measure_walls(&mut self) {
        let side = self.side as i32;
        for z in 0..self.side {
            for x in 0..self.side {
                for index in self.column(x, z) {
                    let open = self.opens[index];
                    if open.area == BLOCKED {
                        self.opens[index].wall = [0, 0];
                        continue;
                    }
                    for (way, (dx, dz)) in WAYS.into_iter().enumerate() {
                        let (x, z) = (x as i32 + dx, z as i32 + dz);
                        let inside = x >= 0 && z >= 0 && x < side && z < side;
                        if inside && open.links[way] == NONE {
                            self.opens[index].wall = [dx as i16, dz as i16];
                        }
                    }
                }
            }
        }
        for index in 0..self.opens.len() {
            self.nearer(index, [[2, 3], [3, 0]]);
        }
        for index in (0..self.opens.len()).rev() {
            self.nearer(index, [[0, 1], [1, 2]]);
        }
    }

    fn nearer(&mut self, index: usize, turns: [[usize; 2]; 2]) {
        let mut best = self.opens[index].wall;
        let length = |wall: [i16; 2]| wall[0].abs().max(wall[1].abs());
        for ways in turns {
            let (mut here, mut away) = (index, [0; 2]);
            for way in ways {
                let next = self.opens[here].links[way];
                if next == NONE {
                    break;
                }
                here = next as usize;
                away = [away[0] + WAYS[way].0 as i16, away[1] + WAYS[way].1 as i16];
                let wall = self.opens[here].wall;
                let wall = [wall[0] + away[0], wall[1] + away[1]];
                if length(wall) < length(best) {
                    best = wall;
                }
            }
        }
        self.opens[index].wall = best;
    }
}
