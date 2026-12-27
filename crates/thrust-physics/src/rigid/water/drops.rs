use thrust_core::math::{IVec3, Vec3, ivec3};

const REACH: f32 = 2.0;
const BITS: u32 = 21;
const HALF: i32 = 1 << (BITS - 1);
const ROWS: [IVec3; 4] = [ivec3(0, 1, 0), ivec3(0, -1, 1), ivec3(0, 0, 1), ivec3(0, 1, 1)];
const PAIRS: usize = 26;
const SOFTENS: f32 = 0.2;
const GAPS: usize = 64;
const BATCH: usize = 64;
const PACKED: f32 = 0.91;

#[derive(Clone, Copy)]
pub struct Pair {
    other: u32,
    slope: Vec3,
}

#[derive(Clone)]
pub struct Walls {
    taken: [f32; GAPS + 1],
}

#[derive(Clone)]
pub struct Drops {
    pub spacing: f32,
    pub places: Vec<Vec3>,
    pub before: Vec<Vec3>,
    pub speeds: Vec<Vec3>,
    pub pairs: Vec<Pair>,
    ends: Vec<u32>,
    pub density: Vec<f32>,
    pub press: Vec<f32>,
    slopes: Vec<Vec3>,
    squares: Vec<f32>,
    keys: Vec<(u64, u32)>,
    spare: Vec<Vec3>,
    whole: f32,
    walls: Walls,
}

fn weight(square: f32) -> f32 {
    let left = (1.0 - square / (REACH * REACH)).max(0.0);
    left * left * left
}

fn key(cell: IVec3) -> u64 {
    let part = |value: i32| (value + HALF).clamp(1, 2 * HALF - 2) as u64;
    part(cell.z) << (2 * BITS) | part(cell.y) << BITS | part(cell.x)
}

fn span(row: IVec3) -> i64 {
    (i64::from(row.z) << (2 * BITS)) + (i64::from(row.y) << BITS) + i64::from(row.x)
}

impl Walls {
    fn new() -> Self {
        let beyond = |gap: f32| {
            let steps = 256;
            let width = (REACH - gap) / steps as f32;
            let slice = |step: usize| {
                let height = gap + (step as f32 + 0.5) * width;
                let rings = (0..steps).map(|ring| {
                    let around = (ring as f32 + 0.5) * REACH / steps as f32;
                    weight(around * around + height * height) * around
                });
                rings.sum::<f32>() * REACH / steps as f32
            };
            (0..steps).map(slice).sum::<f32>() * width
        };
        let whole = 2.0 * beyond(0.0);
        Self {
            taken: std::array::from_fn(|index| beyond(index as f32 * REACH / GAPS as f32) / whole),
        }
    }

    pub fn at(&self, gap: f32) -> [f32; 2] {
        let place = (gap / REACH).clamp(0.0, 1.0) * GAPS as f32;
        let index = (place as usize).min(GAPS - 1);
        let [from, to] = [self.taken[index], self.taken[index + 1]];
        [
            from + (to - from) * (place - index as f32),
            (to - from) * GAPS as f32 / REACH,
        ]
    }
}

impl Drops {
    pub fn new(most: usize, spacing: f32) -> Self {
        let side = REACH as i32;
        let near = (0..(2 * side + 1).pow(3)).map(|index| {
            let wide = 2 * side + 1;
            let cell = ivec3(index % wide, index / wide % wide, index / wide / wide) - side;
            weight(cell.as_vec3().length_squared())
        });
        Self {
            spacing,
            whole: 1.0 / near.sum::<f32>(),
            places: Vec::with_capacity(most),
            before: Vec::with_capacity(most),
            speeds: Vec::with_capacity(most),
            pairs: Vec::with_capacity(most * PAIRS),
            ends: Vec::with_capacity(most + 1),
            density: Vec::with_capacity(most),
            press: Vec::with_capacity(most),
            slopes: Vec::with_capacity(most),
            squares: Vec::with_capacity(most),
            keys: Vec::with_capacity(most),
            spare: Vec::with_capacity(most),
            walls: Walls::new(),
        }
    }

    pub fn reach(&self) -> f32 {
        REACH * self.spacing
    }

    pub fn wall(&self, gap: f32) -> [f32; 2] {
        self.walls.at(gap / self.spacing)
    }

    pub fn count(&self) -> usize {
        self.places.len()
    }

    pub fn add(&mut self, place: Vec3, speed: Vec3) -> bool {
        let fits = self.count() < self.places.capacity();
        if fits {
            self.places.push(place);
            self.before.push(place);
            self.speeds.push(speed);
        }
        fits
    }

    pub fn retain(&mut self, mut stays: impl FnMut(Vec3) -> bool) {
        for index in (0..self.count()).rev() {
            if !stays(self.places[index]) {
                self.places.swap_remove(index);
                self.before.swap_remove(index);
                self.speeds.swap_remove(index);
            }
        }
    }

    pub fn sort(&mut self) {
        let side = 1.0 / self.reach();
        self.keys.clear();
        let keys = self.places.iter().enumerate();
        self.keys
            .extend(keys.map(|(index, place)| (key((place * side).floor().as_ivec3()), index as u32)));
        self.keys.sort_unstable();
        for list in [&mut self.places, &mut self.speeds] {
            self.spare.clear();
            self.spare
                .extend(self.keys.iter().map(|(_, index)| list[*index as usize]));
            std::mem::swap(&mut self.spare, list);
        }
        self.before.clone_from(&self.places);
    }

    pub fn meet(&mut self, apart: impl Fn([usize; 2], [Vec3; 2]) -> bool) {
        self.pairs.clear();
        self.ends.clear();
        self.ends.push(0);
        let most = self.pairs.capacity();
        let far = self.reach() * self.reach();
        let count = self.count();
        let mut rows = [[0; 2]; ROWS.len()];
        let mut next = 0;
        for index in 0..count {
            let (own, place) = (self.keys[index].0, self.places[index]);
            let mut join = |from: usize, until: usize| {
                for start in (from..until).step_by(BATCH) {
                    let batch = &self.places[start..until.min(start + BATCH)];
                    let (mut near, mut found) = ([0u32; BATCH], 0);
                    for (other, there) in (start as u32..).zip(batch) {
                        near[found % BATCH] = other;
                        found += usize::from(there.distance_squared(place) < far);
                    }
                    for other in &near[..found] {
                        let end = *other as usize;
                        if self.pairs.len() < most && !apart([index, end], [place, self.places[end]]) {
                            self.pairs.push(Pair {
                                other: *other,
                                slope: Vec3::ZERO,
                            });
                        }
                    }
                }
            };
            while next < count && self.keys[next].0 <= own + 1 {
                next += 1;
            }
            join(index + 1, next);
            for (row, [first, last]) in ROWS.iter().zip(&mut rows) {
                let middle = own.wrapping_add_signed(span(*row));
                while *first < count && self.keys[*first].0 < middle - 1 {
                    *first += 1;
                }
                while *last < count && self.keys[*last].0 <= middle + 1 {
                    *last += 1;
                }
                join(*first, *last);
            }
            self.ends.push(self.pairs.len() as u32);
        }
    }

    pub fn weigh(&mut self) {
        let count = self.count();
        self.density.clear();
        self.density.resize(count, self.whole);
        self.slopes.clear();
        self.slopes.resize(count, Vec3::ZERO);
        self.squares.clear();
        self.squares.resize(count, 0.0);
        let (small, whole) = (1.0 / self.spacing, self.whole);
        let steep = -6.0 / (REACH * REACH) * whole;
        for index in 0..count {
            let place = self.places[index];
            let (mut density, mut slope, mut square) = (0.0, Vec3::ZERO, 0.0);
            let [from, until] = [self.ends[index], self.ends[index + 1]].map(|end| end as usize);
            for pair in &mut self.pairs[from..until] {
                let other = pair.other as usize;
                let way = (place - self.places[other]) * small;
                let left = (1.0 - way.length_squared() / (REACH * REACH)).max(0.0);
                let weight = left * left * left * whole;
                pair.slope = way * (left * left * steep);
                let own = pair.slope.length_squared();
                density += weight;
                slope += pair.slope;
                square += own;
                self.density[other] += weight;
                self.slopes[other] -= pair.slope;
                self.squares[other] += own;
            }
            self.density[index] += density;
            self.slopes[index] += slope;
            self.squares[index] += square;
        }
    }

    pub fn squeeze(&mut self, free: &[f32], leans: &[Vec3]) {
        self.press.clear();
        for index in 0..self.count() {
            let much = (self.density[index] - free[index] * PACKED).max(0.0);
            let steep = (self.slopes[index] + leans[index]).length_squared() + self.squares[index];
            self.press.push(-much / (steep + SOFTENS));
        }
    }

    pub fn spread(&mut self, leans: &[Vec3]) {
        let much = self.spacing;
        for index in 0..self.count() {
            let press = self.press[index];
            let mut moved = Vec3::ZERO;
            let [from, until] = [self.ends[index], self.ends[index + 1]].map(|end| end as usize);
            for pair in &self.pairs[from..until] {
                let way = pair.slope * ((press + self.press[pair.other as usize]) * much);
                moved += way;
                self.places[pair.other as usize] -= way;
            }
            self.places[index] += moved;
        }
        for ((place, press), lean) in self.places.iter_mut().zip(&self.press).zip(leans) {
            *place += *lean * (press * much);
        }
    }

    pub fn drag(&mut self, share: f32) {
        self.slopes.fill(Vec3::ZERO);
        let whole = self.whole * share;
        let small = 1.0 / self.spacing;
        for index in 0..self.count() {
            let (place, speed) = (self.places[index], self.speeds[index]);
            let mut gained = Vec3::ZERO;
            let [from, until] = [self.ends[index], self.ends[index + 1]].map(|end| end as usize);
            for pair in &self.pairs[from..until] {
                let other = pair.other as usize;
                let square = place.distance_squared(self.places[other]) * small * small;
                let way = (self.speeds[other] - speed) * (weight(square) * whole);
                gained += way;
                self.slopes[other] -= way;
            }
            self.slopes[index] += gained;
        }
        for (speed, way) in self.speeds.iter_mut().zip(&self.slopes) {
            *speed += *way;
        }
    }
}
