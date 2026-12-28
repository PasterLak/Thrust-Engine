use thrust_core::{Error, QuickMap, Result};

pub(crate) const OUTSIDE: u16 = u16::MAX;
pub(crate) const WAYS: [[i32; 2]; 4] = [[1, 0], [0, 1], [-1, 0], [0, -1]];

#[derive(Clone, Copy, Debug)]
pub struct Sheet<'c> {
    pub width: usize,
    pub height: usize,
    pub cells: &'c [u16],
}

impl Sheet<'_> {
    fn at(&self, x: i32, y: i32) -> u16 {
        let inside = |place: i32, size: usize| usize::try_from(place).ok().filter(|place| *place < size);
        match (inside(x, self.width), inside(y, self.height)) {
            (Some(x), Some(y)) => self.cells[y * self.width + x],
            _ => OUTSIDE,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub side: usize,
    pub edges: bool,
    pub mirrored: bool,
    pub turned: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            side: 2,
            edges: true,
            mirrored: false,
            turned: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub kinds: usize,
    pub cells: usize,
    pub work: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            kinds: 1024,
            cells: 1 << 18,
            work: 1 << 28,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Pattern {
    pub(crate) options: Options,
    pub(crate) limits: Limits,
    pub(crate) kinds: usize,
    pub(crate) words: usize,
    pub(crate) cells: Vec<u16>,
    pub(crate) weights: Vec<f32>,
    pub(crate) fits: [Vec<u64>; 4],
}

fn mirrored(cells: &[u16], side: usize) -> Vec<u16> {
    let at = |index: usize| cells[index / side * side + side - 1 - index % side];
    (0..cells.len()).map(at).collect()
}

fn turned(cells: &[u16], side: usize) -> Vec<u16> {
    let at = |index: usize| cells[(side - 1 - index % side) * side + index / side];
    (0..cells.len()).map(at).collect()
}

fn overlap(one: &[u16], other: &[u16], side: usize, [x, y]: [i32; 2]) -> bool {
    let side = side as i32;
    let rows = 0.max(y)..side.min(side + y);
    rows.into_iter().all(|row| {
        let mut columns = 0.max(x)..side.min(side + x);
        columns.all(|column| {
            let own = one[(row * side + column) as usize];
            own == other[((row - y) * side + column - x) as usize]
        })
    })
}

impl Pattern {
    pub fn learn(samples: &[Sheet], options: Options, limits: Limits) -> Result<Self> {
        let side = options.side;
        let wrong = |text: &str| Error::new("patterns.sample", text.to_owned());
        if !(2..=3).contains(&side) {
            return Err(wrong("a pattern looks at 2 or 3 cells at once"));
        }
        let (mut cells, mut weights) = (Vec::new(), Vec::<f32>::new());
        let mut known: QuickMap<Vec<u16>, usize> = QuickMap::default();
        for sample in samples {
            if sample.width.checked_mul(sample.height) != Some(sample.cells.len()) {
                return Err(wrong("a sample has another number of cells than its size"));
            }
            if sample.cells.len() > limits.cells || sample.cells.contains(&OUTSIDE) {
                return Err(wrong("a sample is too large or has a cell with the number 65535"));
            }
            let border = i32::from(options.edges);
            let last = |size: usize| size as i32 + border - side as i32;
            for y in -border..=last(sample.height) {
                for x in -border..=last(sample.width) {
                    let place = |index: usize| ((index % side) as i32 + x, (index / side) as i32 + y);
                    let cell = |index: usize| {
                        let (x, y) = place(index);
                        sample.at(x, y)
                    };
                    let mut own: Vec<u16> = (0..side * side).map(cell).collect();
                    for turn in 0..if options.turned { 4 } else { 1 } {
                        if turn > 0 {
                            own = turned(&own, side);
                        }
                        let other = options.mirrored.then(|| mirrored(&own, side));
                        for shape in [Some(own.clone()), other].into_iter().flatten() {
                            let id = *known.entry(shape).or_insert_with_key(|shape| {
                                cells.extend_from_slice(shape);
                                weights.push(0.0);
                                weights.len() - 1
                            });
                            weights[id] += 1.0;
                        }
                    }
                    if weights.len() > limits.kinds {
                        let most = limits.kinds;
                        let text = format!("the sample has more than {most} different places");
                        return Err(Error::new("patterns.limit", text));
                    }
                }
            }
        }
        if weights.is_empty() {
            return Err(wrong("the sample is smaller than one pattern"));
        }
        let kinds = weights.len();
        let words = kinds.div_ceil(64);
        let area = side * side;
        let fits = WAYS.map(|way| {
            let mut fits = vec![0_u64; kinds * words];
            for (one, own) in cells.chunks_exact(area).enumerate() {
                for (two, other) in cells.chunks_exact(area).enumerate() {
                    if overlap(own, other, side, way) {
                        fits[one * words + two / 64] |= 1 << (two % 64);
                    }
                }
            }
            fits
        });
        Ok(Self {
            options,
            limits,
            kinds,
            words,
            cells,
            weights,
            fits,
        })
    }

    pub fn kinds(&self) -> usize {
        self.kinds
    }
}
