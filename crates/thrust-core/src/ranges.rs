pub struct Ranges {
    free: Vec<(u64, u64)>,
    size: u64,
}

impl Ranges {
    pub fn new(size: u64) -> Self {
        let mut ranges = Self {
            free: Vec::new(),
            size: 0,
        };
        ranges.grow(size);
        ranges
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    pub fn grow(&mut self, size: u64) {
        let old = std::mem::replace(&mut self.size, size);
        self.give(old, size - old);
    }

    pub fn used(&self) -> u64 {
        self.size - self.available()
    }

    pub fn available(&self) -> u64 {
        self.free.iter().map(|(_, length)| length).sum()
    }

    pub fn take(&mut self, size: u64, alignment: u64) -> Option<u64> {
        if size == 0 {
            return Some(0);
        }
        let fits = |&(start, length): &(u64, u64)| {
            let offset = start.next_multiple_of(alignment);
            (offset + size <= start + length).then_some(offset)
        };
        let (index, offset) = self
            .free
            .iter()
            .enumerate()
            .filter_map(|(index, range)| Some((index, fits(range)?)))
            .min_by_key(|(index, _)| self.free[*index].1)?;
        let (start, length) = self.free[index];
        let (before, after) = (offset - start, start + length - offset - size);
        match (before, after) {
            (0, 0) => {
                self.free.remove(index);
            }
            (0, _) => self.free[index] = (offset + size, after),
            (_, 0) => self.free[index] = (start, before),
            _ => {
                self.free[index] = (start, before);
                self.free.insert(index + 1, (offset + size, after));
            }
        }
        Some(offset)
    }

    pub fn give(&mut self, offset: u64, size: u64) {
        if size == 0 {
            return;
        }
        let index = self.free.partition_point(|(start, _)| *start < offset);
        self.free.insert(index, (offset, size));
        if index + 1 < self.free.len() && offset + size == self.free[index + 1].0 {
            self.free[index].1 += self.free[index + 1].1;
            self.free.remove(index + 1);
        }
        if index > 0 && self.free[index - 1].0 + self.free[index - 1].1 == self.free[index].0 {
            self.free[index - 1].1 += self.free[index].1;
            self.free.remove(index);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.used() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freed_ranges_merge_in_any_order() {
        for order in [[0, 1, 2], [2, 0, 1], [1, 2, 0], [1, 0, 2]] {
            let mut ranges = Ranges::new(1000);
            let offsets = [100, 300, 200].map(|size| (ranges.take(size, 64), size));
            assert_eq!(offsets.map(|(offset, _)| offset), [Some(0), Some(128), Some(448)]);
            assert_eq!(ranges.take(500, 64), None);
            for index in order {
                let (offset, size) = offsets[index];
                ranges.give(offset.unwrap_or(0), size);
            }
            assert!(ranges.is_empty());
        }
    }

    #[test]
    fn the_smallest_fitting_hole_is_used() {
        let mut ranges = Ranges::new(1000);
        let first = ranges.take(300, 1);
        let wall = ranges.take(10, 1);
        assert_eq!((first, wall), (Some(0), Some(300)));
        ranges.give(0, 300);
        assert_eq!(ranges.take(200, 1), Some(0));
        assert_eq!(ranges.take(600, 1), Some(310));
    }

    #[test]
    fn growing_adds_room_at_the_end() {
        let mut ranges = Ranges::new(8);
        assert_eq!(ranges.take(6, 1), Some(0));
        assert_eq!(ranges.take(4, 1), None);
        ranges.grow(16);
        assert_eq!(ranges.take(10, 1), Some(6));
        assert_eq!((ranges.size(), ranges.used()), (16, 16));
        assert_eq!(ranges.take(0, 1), Some(0));
    }

    #[test]
    fn random_use_never_hands_out_a_place_twice() {
        let mut ranges = Ranges::new(4096);
        let mut held: Vec<(u64, u64)> = Vec::new();
        let mut random = crate::Random::new(7);
        for _ in 0..5000 {
            if held.is_empty() || random.unit() < 0.5 {
                let size = 1 + random.index(59) as u64;
                if let Some(start) = ranges.take(size, 1) {
                    let apart = |(other, long): &(u64, u64)| other + long <= start || start + size <= *other;
                    assert!(held.iter().all(apart));
                    held.push((start, size));
                }
            } else {
                let (start, size) = held.swap_remove(random.index(held.len()));
                ranges.give(start, size);
            }
        }
        assert_eq!(ranges.used(), held.iter().map(|(_, size)| size).sum::<u64>());
    }
}
