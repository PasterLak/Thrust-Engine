use std::sync::Arc;
use thrust_core::math::{Vec2, Vec3, vec2, vec3};

const SIDE: usize = 128;
const STAGES: u32 = SIDE.trailing_zeros();
const CELLS: usize = SIDE * SIDE;
const DRAWN_SIDE: u32 = 256;
const TILE: f32 = 93.0;
const LONGEST: f32 = 0.05;
const SHORTEST: f32 = 4.2;
const CHOP: f32 = 0.85;
const SALT: u32 = 71;
const BETWEEN: f64 = 0.1;
const SEARCHES: usize = 3;
const STEP: f32 = std::f32::consts::TAU / TILE;

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "bytes", derive(serde::Serialize, serde::Deserialize))]
pub struct SwellDesc {
    pub wind: f32,
    pub heading: Vec2,
    pub strength: f32,
}

impl Default for SwellDesc {
    fn default() -> Self {
        Self {
            wind: 0.4,
            heading: Vec2::X,
            strength: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wave {
    pub height: f32,
    pub speed: Vec3,
}

#[derive(Clone, Copy, Default)]
struct Source {
    with: Vec2,
    against: Vec2,
    along: Vec2,
    pace: f32,
}

#[derive(Clone)]
#[cfg_attr(
    feature = "bytes",
    derive(serde::Serialize, serde::Deserialize),
    serde(into = "Moment", from = "Moment")
)]
pub struct Swell {
    desc: SwellDesc,
    sources: Arc<[Source]>,
    sheets: [Arc<[Vec3]>; 2],
    highest: [f32; 2],
    key: i64,
    time: f64,
    origin: Vec2,
}

#[cfg(feature = "bytes")]
#[derive(serde::Serialize, serde::Deserialize)]
struct Moment {
    desc: SwellDesc,
    time: f64,
    origin: Vec2,
}

#[cfg(feature = "bytes")]
impl From<Swell> for Moment {
    fn from(swell: Swell) -> Self {
        Self {
            desc: swell.desc,
            time: swell.time,
            origin: swell.origin,
        }
    }
}

#[cfg(feature = "bytes")]
impl From<Moment> for Swell {
    fn from(moment: Moment) -> Self {
        let mut swell = Self::new(moment.desc);
        swell.go(moment.time);
        swell.origin = moment.origin;
        swell
    }
}

fn times(a: Vec2, b: Vec2) -> Vec2 {
    vec2(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x)
}

fn gaussian(cell: [u32; 2]) -> Vec2 {
    let mut state = cell[0]
        .wrapping_add(cell[1].wrapping_mul(8192))
        .wrapping_add(SALT.wrapping_mul(2_654_435_761));
    let mut next = || {
        state = state.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
        let word = ((state >> ((state >> 28) + 4)) ^ state).wrapping_mul(277_803_737);
        (((word >> 22) ^ word) >> 8) as f32 / 16_777_216.0
    };
    next();
    let (size, turn) = (next(), next());
    Vec2::from_angle(std::f32::consts::TAU * turn) * (-2.0 * size.max(1e-6).ln()).sqrt()
}

fn number(cell: [u32; 2]) -> Vec2 {
    cell.map(|cell| (cell as f32 - DRAWN_SIDE as f32 * 0.5) * STEP)
        .into()
}

fn still(desc: &SwellDesc, cell: [u32; 2]) -> Vec2 {
    let wave = number(cell);
    let size = wave.length();
    if cell.contains(&0) || !(LONGEST..SHORTEST).contains(&size) {
        return Vec2::ZERO;
    }
    let facing = (wave / size).dot(desc.heading).max(0.0);
    let narrow = std::f32::consts::FRAC_2_PI * facing * facing;
    let broad = 0.5 * std::f32::consts::FRAC_1_PI;
    let mixed = (0.12 + 0.12 * size.max(1.0).log2()).clamp(0.0, 1.0);
    let spread = narrow + (broad - narrow) * mixed;
    let peak = std::f32::consts::TAU / (2.0 + 13.0 * desc.wind);
    let grown = (-1.25 * (peak / size).powi(2)).exp() * (-(size / 260.0).powi(2)).exp();
    let steepness = 0.00035 + 0.0019 * desc.wind * desc.wind;
    let density = steepness / std::f32::consts::LN_2 * grown * spread / size.powi(4);
    gaussian(cell) * ((density * 0.5).sqrt() * STEP * desc.strength)
}

fn source(desc: &SwellDesc, cell: [u32; 2]) -> Source {
    let wave = number(cell);
    let size = wave.length().max(1e-4);
    Source {
        with: still(desc, cell),
        against: still(desc, cell.map(|cell| (DRAWN_SIDE - cell) % DRAWN_SIDE)) * vec2(1.0, -1.0),
        along: wave / size,
        pace: (9.81 * size + 0.000_074 * size.powi(3)).sqrt(),
    }
}

fn sources(desc: &SwellDesc) -> Arc<[Source]> {
    let first = (DRAWN_SIDE - SIDE as u32) / 2;
    let cell = |index: usize| [index % SIDE, index / SIDE].map(|cell| first + cell as u32);
    (0..CELLS).map(|index| source(desc, cell(index))).collect()
}

fn transform(line: &mut [[Vec2; 2]; SIDE], twiddles: &[Vec2; SIDE / 2]) {
    for index in 0..SIDE {
        let other = index.reverse_bits() >> (usize::BITS - STAGES);
        if index < other {
            line.swap(index, other);
        }
    }
    for stage in 0..STAGES {
        let span = 1 << stage;
        for block in line.chunks_exact_mut(span * 2) {
            let (low, high) = block.split_at_mut(span);
            for (offset, (low, high)) in low.iter_mut().zip(high).enumerate() {
                let twiddle = twiddles[offset << (STAGES - 1 - stage)];
                for (low, high) in low.iter_mut().zip(high) {
                    let turned = times(*high, twiddle);
                    (*low, *high) = (*low + turned, *low - turned);
                }
            }
        }
    }
}

fn fill(sheet: &mut [Vec3], sources: &[Source], time: f64) {
    let twiddles =
        std::array::from_fn(|index| Vec2::from_angle(std::f32::consts::TAU * index as f32 / SIDE as f32));
    let mut grid = [[[Vec2::ZERO; 2]; SIDE]; SIDE];
    for (row, sources) in grid.iter_mut().zip(sources.as_chunks::<SIDE>().0) {
        let mut any = false;
        for (cell, source) in row.iter_mut().zip(sources) {
            if source.with == Vec2::ZERO && source.against == Vec2::ZERO {
                continue;
            }
            any = true;
            let turn = (time * f64::from(source.pace)).rem_euclid(std::f64::consts::TAU) as f32;
            let spin = Vec2::from_angle(-turn);
            let height = times(source.with, spin) + times(source.against, vec2(spin.x, -spin.y));
            let across = vec2(height.y, -height.x) * source.along.y;
            *cell = [height * (1.0 + source.along.x), across];
        }
        if any {
            transform(row, &twiddles);
        }
    }
    let mut column = [[Vec2::ZERO; 2]; SIDE];
    for x in 0..SIDE {
        for (cell, row) in column.iter_mut().zip(&grid) {
            *cell = row[x];
        }
        transform(&mut column, &twiddles);
        for (y, [first, second]) in column.iter().enumerate() {
            let sign = if (x + y) & 1 == 0 { 1.0 } else { -1.0 };
            sheet[y * SIDE + x] = vec3(first.y * CHOP, first.x, second.x * CHOP) * sign;
        }
    }
}

fn wrap(place: Vec2) -> Vec2 {
    let turned = |part: f32| match part {
        part if part < 0.0 => part + TILE,
        part if part >= TILE => part - TILE,
        part => part,
    };
    vec2(turned(place.x), turned(place.y))
}

fn sample(sheets: [&[Vec3; CELLS]; 2], place: Vec2) -> [Vec3; 2] {
    let spot = place * (SIDE as f32 / TILE);
    let [x, y] = spot.to_array().map(|part| part as i32 as usize % SIDE);
    let part = spot - spot.trunc();
    let rows = [y * SIDE, (y + 1) % SIDE * SIDE];
    let next = (x + 1) % SIDE;
    sheets.map(|sheet| {
        let [near, far] = rows.map(|row| sheet[row + x].lerp(sheet[row + next], part.x));
        near.lerp(far, part.y)
    })
}

fn weights(part: f32) -> [f32; 4] {
    let (square, cube) = (part * part, part * part * part);
    [
        -0.5 * part + square - 0.5 * cube,
        1.0 - 2.5 * square + 1.5 * cube,
        0.5 * part + 2.0 * square - 1.5 * cube,
        0.5 * (cube - square),
    ]
}

fn smooth(sheets: [&[Vec3; CELLS]; 2], place: Vec2) -> [Vec3; 2] {
    let spot = place * (SIDE as f32 / TILE);
    let base = spot.trunc();
    let [across, down] = (spot - base).to_array().map(weights);
    let [x, y] = base.to_array().map(|base| base as i32 as usize + SIDE - 1);
    let mut totals = [Vec3::ZERO; 2];
    for (row, down) in down.into_iter().enumerate() {
        let line = (y + row) % SIDE * SIDE;
        for (column, across) in across.into_iter().enumerate() {
            let cell = line + (x + column) % SIDE;
            for (total, sheet) in totals.iter_mut().zip(sheets) {
                *total += sheet[cell] * (down * across);
            }
        }
    }
    totals
}

impl Swell {
    pub fn new(desc: SwellDesc) -> Self {
        let mut swell = Self {
            desc,
            sources: sources(&desc),
            sheets: std::array::from_fn(|_| vec![Vec3::ZERO; CELLS].into()),
            highest: [0.0; 2],
            key: i64::MIN,
            time: 0.0,
            origin: Vec2::ZERO,
        };
        swell.go(0.0);
        swell
    }

    pub fn desc(&self) -> &SwellDesc {
        &self.desc
    }

    pub fn time(&self) -> f64 {
        self.time
    }

    pub fn change(&mut self, desc: SwellDesc) {
        if desc != self.desc {
            self.desc = desc;
            self.sources = sources(&desc);
            self.key = i64::MIN;
            self.go(self.time);
        }
    }

    pub fn go(&mut self, time: f64) {
        self.time = time;
        let key = (time / BETWEEN).floor() as i64;
        if key == self.key {
            return;
        }
        let next = self.key.checked_add(1) == Some(key);
        self.sheets.swap(0, 1);
        self.highest.swap(0, 1);
        self.key = key;
        for ahead in usize::from(next)..2 {
            if Arc::get_mut(&mut self.sheets[ahead]).is_none() {
                self.sheets[ahead] = vec![Vec3::ZERO; CELLS].into();
            }
            if let Some(sheet) = Arc::get_mut(&mut self.sheets[ahead]) {
                fill(sheet, &self.sources, (key + ahead as i64) as f64 * BETWEEN);
                self.highest[ahead] = sheet.iter().fold(0.0, |most, cell| cell.y.max(most));
            }
        }
    }

    pub fn highest(&self) -> f32 {
        self.highest[0].max(self.highest[1])
    }

    pub fn shift(&mut self, way: Vec2) {
        self.origin = (self.origin + way).rem_euclid(Vec2::splat(TILE));
    }

    pub fn at(&self, place: Vec2) -> Wave {
        let place = (place + self.origin).rem_euclid(Vec2::splat(TILE));
        let part = (self.time / BETWEEN - self.key as f64) as f32;
        let [Some(now), Some(soon)] = [0, 1].map(|sheet| self.sheets[sheet].first_chunk()) else {
            return Wave::default();
        };
        let mut spot = place;
        for _ in 0..SEARCHES {
            let [first, second] = sample([now, soon], spot);
            let moved = first.lerp(second, part);
            spot = wrap(place - vec2(moved.x, moved.z));
        }
        let both = smooth([now, soon], spot);
        Wave {
            height: both[0].y + (both[1].y - both[0].y) * part,
            speed: (both[1] - both[0]) / BETWEEN as f32,
        }
    }
}

#[cfg(test)]
mod tests;
