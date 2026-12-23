use crate::Aabb;
use thrust_core::math::{IVec3, Vec3};

#[derive(Clone, Copy)]
struct Entry {
    position: Vec3,
    id: u32,
}

pub struct SpatialHash {
    inverse_cell: f32,
    starts: Vec<u32>,
    entries: Vec<Entry>,
    buckets: Vec<u32>,
}

impl SpatialHash {
    pub fn new(cell_size: f32) -> Self {
        assert!(cell_size > 0.0, "cell size must be positive");
        Self {
            inverse_cell: 1.0 / cell_size,
            starts: vec![0; 2],
            entries: Vec::new(),
            buckets: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn rebuild(&mut self, positions: &[Vec3]) {
        let count = positions.len().next_power_of_two().max(1);
        self.starts.clear();
        self.starts.resize(count + 1, 0);
        self.buckets.clear();
        let (inverse, mask) = (self.inverse_cell, count as u32 - 1);
        self.buckets.extend(
            positions
                .iter()
                .map(|position| hash(cell(*position, inverse)) & mask),
        );
        for bucket in &self.buckets {
            self.starts[*bucket as usize] += 1;
        }
        let mut total = 0;
        for start in &mut self.starts {
            total += *start;
            *start = total;
        }
        self.entries.resize(
            positions.len(),
            Entry {
                position: Vec3::ZERO,
                id: 0,
            },
        );
        for (index, bucket) in self.buckets.iter().enumerate().rev() {
            let slot = &mut self.starts[*bucket as usize];
            *slot -= 1;
            self.entries[*slot as usize] = Entry {
                position: positions[index],
                id: index as u32,
            };
        }
    }

    pub fn query(&self, bounds: &Aabb, mut visit: impl FnMut(u32)) {
        self.scan(bounds, |position| bounds.contains_point(position), &mut visit);
    }

    pub fn query_radius(&self, center: Vec3, radius: f32, mut visit: impl FnMut(u32)) {
        let limit = radius * radius;
        let bounds = Aabb::around(center, Vec3::splat(radius));
        self.scan(
            &bounds,
            |position| position.distance_squared(center) <= limit,
            &mut visit,
        );
    }

    #[inline]
    fn scan(&self, bounds: &Aabb, accept: impl Fn(Vec3) -> bool, visit: &mut impl FnMut(u32)) {
        let (low, high) = (
            cell(bounds.min, self.inverse_cell),
            cell(bounds.max, self.inverse_cell),
        );
        let size = (high.as_i64vec3() - low.as_i64vec3() + 1).max(thrust_core::math::I64Vec3::ZERO);
        let cells = size.x.saturating_mul(size.y).saturating_mul(size.z);
        if cells >= self.entries.len() as i64 {
            self.entries
                .iter()
                .filter(|entry| accept(entry.position))
                .for_each(|entry| visit(entry.id));
            return;
        }
        let mask = self.starts.len() as u32 - 2;
        for z in low.z..=high.z {
            for y in low.y..=high.y {
                for x in low.x..=high.x {
                    let here = IVec3::new(x, y, z);
                    let bucket = (hash(here) & mask) as usize;
                    let range = self.starts[bucket] as usize..self.starts[bucket + 1] as usize;
                    for entry in &self.entries[range] {
                        if accept(entry.position) && cell(entry.position, self.inverse_cell) == here {
                            visit(entry.id);
                        }
                    }
                }
            }
        }
    }
}

#[inline]
fn cell(position: Vec3, inverse: f32) -> IVec3 {
    (position * inverse).floor().as_ivec3()
}

#[inline]
fn hash(cell: IVec3) -> u32 {
    let mixed = (cell.x as u32).wrapping_mul(73_856_093)
        ^ (cell.y as u32).wrapping_mul(19_349_663)
        ^ (cell.z as u32).wrapping_mul(83_492_791);
    mixed ^ (mixed >> 15)
}
