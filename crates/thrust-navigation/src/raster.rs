use thrust_core::math::Vec3;

pub(crate) const NONE: u32 = u32::MAX;
const HAIR: f32 = 1e-3;

#[derive(Clone, Copy)]
pub(crate) struct Span {
    pub bottom: f32,
    pub top: f32,
    pub area: u8,
    pub lid: bool,
    pub next: u32,
}

#[derive(Clone, Copy)]
struct Outline {
    points: [Vec3; 8],
    count: usize,
}

impl Outline {
    const EMPTY: Self = Self {
        points: [Vec3::ZERO; 8],
        count: 0,
    };

    fn push(&mut self, point: Vec3) {
        if self.count < self.points.len() {
            self.points[self.count] = point;
            self.count += 1;
        }
    }

    fn used(&self) -> &[Vec3] {
        &self.points[..self.count]
    }

    fn cut(&self, axis: usize, at: f32) -> [Self; 2] {
        let mut parts = [Self::EMPTY; 2];
        let points = self.used();
        for (index, end) in points.iter().enumerate() {
            let start = points[(index + points.len() - 1) % points.len()];
            let (a, b) = (start[axis] - at, end[axis] - at);
            if (a < 0.0 && b > 0.0) || (a > 0.0 && b < 0.0) {
                let mut middle = start.lerp(*end, a / (a - b));
                middle[axis] = at;
                parts[0].push(middle);
                parts[1].push(middle);
            }
            if b <= 0.0 {
                parts[0].push(*end);
            }
            if b >= 0.0 {
                parts[1].push(*end);
            }
        }
        parts
    }

    fn range(&self, axis: usize) -> (f32, f32) {
        let values = self.used().iter().map(|point| point[axis]);
        values.fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), value| {
            (low.min(value), high.max(value))
        })
    }
}

pub(crate) struct Columns {
    pub side: usize,
    pub heads: Vec<u32>,
    pub spans: Vec<Span>,
    merging: f32,
}

impl Columns {
    pub fn new(side: usize, merging: f32) -> Self {
        Self {
            side,
            heads: vec![NONE; side * side],
            spans: Vec::new(),
            merging,
        }
    }

    pub fn clear(&mut self) {
        self.heads.fill(NONE);
        self.spans.clear();
    }

    fn cells(&self, (low, high): (f32, f32)) -> std::ops::Range<usize> {
        let last = self.side as f32;
        if high < 0.0 || low >= last {
            return 0..0;
        }
        let first = (low + HAIR).floor();
        let end = (high - HAIR).floor().max(first) + 1.0;
        first.max(0.0) as usize..end.min(last) as usize
    }

    pub fn draw(&mut self, corners: [Vec3; 3], area: u8, lid: bool) {
        let mut rest = Outline::EMPTY;
        corners.iter().for_each(|corner| rest.push(*corner));
        if self.cells(rest.range(0)).is_empty() {
            return;
        }
        let rows = self.cells(rest.range(2));
        if rest.range(2).0 < rows.start as f32 - HAIR {
            [_, rest] = rest.cut(2, rows.start as f32);
        }
        for z in rows.clone() {
            let mut row = rest;
            if z + 1 < rows.end || rest.range(2).1 > rows.end as f32 + HAIR {
                [row, rest] = rest.cut(2, (z + 1) as f32);
            }
            if row.count < 2 {
                continue;
            }
            let columns = self.cells(row.range(0));
            if row.range(0).0 < columns.start as f32 - HAIR {
                [_, row] = row.cut(0, columns.start as f32);
            }
            for x in columns.clone() {
                let mut part = row;
                if x + 1 < columns.end || row.range(0).1 > columns.end as f32 + HAIR {
                    [part, row] = row.cut(0, (x + 1) as f32);
                }
                if part.count > 0 {
                    let (bottom, top) = part.range(1);
                    self.fill(z * self.side + x, bottom, top, area, lid);
                }
            }
        }
    }

    fn fill(&mut self, column: usize, mut bottom: f32, mut top: f32, mut area: u8, mut lid: bool) {
        let mut before = NONE;
        let mut here = self.heads[column];
        while here != NONE {
            let span = self.spans[here as usize];
            if span.bottom > top + HAIR {
                break;
            }
            if span.top + HAIR < bottom {
                before = here;
                here = span.next;
                continue;
            }
            let close = (span.top - top).abs() <= self.merging;
            area = if close {
                if area == 0 || (span.area != 0 && span.top > top) {
                    span.area
                } else {
                    area
                }
            } else if span.top > top {
                span.area
            } else {
                area
            };
            if span.bottom < bottom - HAIR || (span.bottom < bottom + HAIR && !span.lid) {
                lid = span.lid;
            }
            bottom = bottom.min(span.bottom);
            top = top.max(span.top);
            here = span.next;
            match before {
                NONE => self.heads[column] = here,
                before => self.spans[before as usize].next = here,
            }
        }
        let new = self.spans.len() as u32;
        self.spans.push(Span {
            bottom,
            top,
            area,
            lid,
            next: here,
        });
        match before {
            NONE => self.heads[column] = new,
            before => self.spans[before as usize].next = new,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_core::math::vec3;

    fn column(columns: &Columns, x: usize, z: usize) -> Vec<(f32, f32, u8)> {
        let mut here = columns.heads[z * columns.side + x];
        let mut found = Vec::new();
        while here != NONE {
            let span = columns.spans[here as usize];
            found.push((span.bottom, span.top, span.area));
            here = span.next;
        }
        found
    }

    #[test]
    fn a_slope_fills_each_cell_with_its_own_heights() {
        let mut columns = Columns::new(4, 0.05);
        columns.draw(
            [vec3(0.0, 0.0, 0.0), vec3(0.0, 0.0, 4.0), vec3(4.0, 4.0, 0.0)],
            1,
            false,
        );
        columns.draw(
            [vec3(4.0, 4.0, 0.0), vec3(0.0, 0.0, 4.0), vec3(4.0, 4.0, 4.0)],
            1,
            false,
        );
        for z in 0..4 {
            for x in 0..4 {
                let spans = column(&columns, x, z);
                assert_eq!(spans.len(), 1);
                assert!((spans[0].0 - x as f32).abs() < 1e-5 && (spans[0].1 - x as f32 - 1.0).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn a_wall_covers_the_floor_and_a_ceiling_stays_apart() {
        let mut columns = Columns::new(4, 0.05);
        columns.draw(
            [
                vec3(-9.0, 0.0, -9.0),
                vec3(-9.0, 0.0, 30.0),
                vec3(30.0, 0.0, -9.0),
            ],
            1,
            false,
        );
        columns.draw(
            [
                vec3(-9.0, 5.0, -9.0),
                vec3(-9.0, 5.0, 30.0),
                vec3(30.0, 5.0, -9.0),
            ],
            2,
            false,
        );
        columns.draw(
            [vec3(1.5, 0.0, 0.0), vec3(1.5, 3.0, 0.0), vec3(1.5, 0.0, 8.0)],
            0,
            false,
        );
        assert_eq!(column(&columns, 0, 0), [(0.0, 0.0, 1), (5.0, 5.0, 2)]);
        let wall = column(&columns, 1, 0);
        assert_eq!((wall.len(), wall[0].2, wall[0].1), (2, 0, 3.0));
    }
}
