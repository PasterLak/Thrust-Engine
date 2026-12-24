pub struct Ranges {
    free: Vec<(u64, u64)>,
    size: u64,
}

impl Ranges {
    pub fn new(size: u64) -> Self {
        Self {
            free: vec![(0, size)],
            size,
        }
    }

    pub fn available(&self) -> u64 {
        self.free.iter().map(|(_, length)| length).sum()
    }

    pub fn take(&mut self, size: u64, alignment: u64) -> Option<u64> {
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
        self.free == [(0, self.size)]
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
}
