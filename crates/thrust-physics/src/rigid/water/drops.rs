use super::shares::{LEAST, Pair, SHARES, Share, Sum, scatter};
use crate::rigid::cores::Crew;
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

#[derive(Clone)]
pub struct Walls {
    taken: [f32; GAPS + 1],
}

pub struct Drops {
    pub spacing: f32,
    pub places: Vec<Vec3>,
    pub before: Vec<Vec3>,
    pub speeds: Vec<Vec3>,
    pub shares: Vec<Share>,
    pub busy: usize,
    pub each: usize,
    pub press: Vec<f32>,
    sums: Vec<Sum>,
    ways: Vec<Vec3>,
    pub keys: Vec<(u64, u32)>,
    spare: Vec<Vec3>,
    whole: f32,
    walls: Walls,
}

fn weight(square: f32) -> f32 {
    let left = (1.0 - square / (REACH * REACH)).max(0.0);
    left * left * left
}

pub fn key(cell: IVec3) -> u64 {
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
        Self::with(most, spacing, Walls::new())
    }

    pub fn empty_like(&self, most: usize) -> Self {
        Self::with(most, self.spacing, self.walls.clone())
    }

    fn with(most: usize, spacing: f32, walls: Walls) -> Self {
        let side = REACH as i32;
        let near = (0..(2 * side + 1).pow(3)).map(|index| {
            let wide = 2 * side + 1;
            let cell = ivec3(index % wide, index / wide % wide, index / wide / wide) - side;
            weight(cell.as_vec3().length_squared())
        });
        let each = most.div_ceil(SHARES).max(LEAST);
        let shares = most.div_ceil(each).max(1);
        Self {
            spacing,
            shares: (0..shares).map(|_| Share::new(each, each * PAIRS)).collect(),
            busy: 0,
            each,
            whole: 1.0 / near.sum::<f32>(),
            places: Vec::with_capacity(most),
            before: Vec::with_capacity(most),
            speeds: Vec::with_capacity(most),
            press: Vec::with_capacity(most),
            sums: Vec::with_capacity(most),
            ways: Vec::with_capacity(most),
            keys: Vec::with_capacity(most),
            spare: Vec::with_capacity(most),
            walls,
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

    pub fn deal(&mut self) {
        let count = self.count();
        self.busy = count.div_ceil(self.each);
        for (index, share) in self.shares.iter_mut().enumerate() {
            let [from, until] = [index, index + 1].map(|end| (end * self.each).min(count));
            share.takes(from..until);
        }
    }

    pub fn meet(&mut self, crew: &Crew, apart: impl Fn([usize; 2], [Vec3; 2]) -> bool + Sync) {
        let (keys, places) = (&self.keys[..], &self.places[..]);
        let far = self.reach() * self.reach();
        crew.each(&mut self.shares[..self.busy], |share| {
            gather(share, keys, places, far, &apart);
        });
    }

    pub fn weigh(&mut self, crew: &Crew) {
        let (small, whole) = (1.0 / self.spacing, self.whole);
        let steep = -6.0 / (REACH * REACH) * whole;
        let places = &self.places[..];
        let shares = &mut self.shares[..self.busy];
        scatter(crew, shares, &mut self.sums, |index, pair| {
            let way = (places[index] - places[pair.other as usize]) * small;
            let left = (1.0 - way.length_squared() / (REACH * REACH)).max(0.0);
            pair.slope = way * (left * left * steep);
            let sum = Sum {
                slope: pair.slope,
                density: left * left * left * whole,
                square: pair.slope.length_squared(),
            };
            let other = Sum {
                slope: -pair.slope,
                ..sum
            };
            [sum, other]
        });
    }

    pub fn squeeze(&mut self, free: &[f32], leans: &[Vec3]) {
        self.press.clear();
        let walls = free.iter().zip(leans);
        self.press
            .extend(self.sums.iter().zip(walls).map(|(sum, (free, lean))| {
                let much = (sum.density + self.whole - free * PACKED).max(0.0);
                let steep = (sum.slope + *lean).length_squared() + sum.square;
                -much / (steep + SOFTENS)
            }));
    }

    pub fn spread(&mut self, crew: &Crew, leans: &[Vec3]) {
        let much = self.spacing;
        let press = &self.press[..];
        let shares = &mut self.shares[..self.busy];
        scatter(crew, shares, &mut self.ways, |index, pair| {
            let way = pair.slope * (press[index] + press[pair.other as usize]);
            [way, -way]
        });
        let walls = self.press.iter().zip(leans);
        for ((place, way), (press, lean)) in self.places.iter_mut().zip(&self.ways).zip(walls) {
            *place += (*way + *lean * *press) * much;
        }
    }

    pub fn drag(&mut self, crew: &Crew, share: f32) {
        let whole = self.whole * share;
        let small = 1.0 / self.spacing;
        let (places, speeds) = (&self.places[..], &self.speeds[..]);
        let shares = &mut self.shares[..self.busy];
        scatter(crew, shares, &mut self.ways, |index, pair| {
            let other = pair.other as usize;
            let square = places[index].distance_squared(places[other]) * small * small;
            let way = (speeds[other] - speeds[index]) * (weight(square) * whole);
            [way, -way]
        });
        for (speed, way) in self.speeds.iter_mut().zip(&self.ways) {
            *speed += *way;
        }
    }
}

fn gather(
    share: &mut Share,
    keys: &[(u64, u32)],
    places: &[Vec3],
    far: f32,
    apart: &impl Fn([usize; 2], [Vec3; 2]) -> bool,
) {
    let count = places.len();
    let most = share.pairs.capacity();
    share.pairs.clear();
    share.ends.clear();
    share.ends.push(0);
    share.beyond = share.until;
    let Some((start, _)) = keys.get(share.from) else {
        return;
    };
    let mut rows = ROWS.map(|row| {
        let middle = start.wrapping_add_signed(span(row));
        [keys.partition_point(|(key, _)| *key < middle - 1); 2]
    });
    let mut next = share.from;
    for index in share.from..share.until {
        let (own, place) = (keys[index].0, places[index]);
        let mut join = |from: usize, until: usize| {
            for start in (from..until).step_by(BATCH) {
                let batch = &places[start..until.min(start + BATCH)];
                let (mut near, mut found) = ([0u32; BATCH], 0);
                for (other, there) in (start as u32..).zip(batch) {
                    near[found % BATCH] = other;
                    found += usize::from(there.distance_squared(place) < far);
                }
                for other in &near[..found] {
                    let end = *other as usize;
                    if share.pairs.len() < most && !apart([index, end], [place, places[end]]) {
                        share.beyond = share.beyond.max(end + 1);
                        share.pairs.push(Pair {
                            other: *other,
                            slope: Vec3::ZERO,
                        });
                    }
                }
            }
        };
        while next < count && keys[next].0 <= own + 1 {
            next += 1;
        }
        join(index + 1, next);
        for (row, [first, last]) in ROWS.iter().zip(&mut rows) {
            let middle = own.wrapping_add_signed(span(*row));
            while *first < count && keys[*first].0 < middle - 1 {
                *first += 1;
            }
            while *last < count && keys[*last].0 <= middle + 1 {
                *last += 1;
            }
            join(*first, *last);
        }
        share.ends.push(share.pairs.len() as u32);
    }
}
