pub(crate) struct Ranges {
    free: Vec<(u32, u32)>,
}

impl Ranges {
    pub fn new(size: u32) -> Self {
        Self {
            free: vec![(0, size)],
        }
    }

    pub fn take(&mut self, count: u32) -> Option<u32> {
        let index = self.free.iter().position(|(_, length)| *length >= count)?;
        let (start, length) = self.free[index];
        if length == count {
            self.free.remove(index);
        } else {
            self.free[index] = (start + count, length - count);
        }
        Some(start)
    }

    pub fn give(&mut self, start: u32, count: u32) {
        if count == 0 {
            return;
        }
        let index = self.free.partition_point(|(first, _)| *first < start);
        self.free.insert(index, (start, count));
        if index + 1 < self.free.len() && start + count == self.free[index + 1].0 {
            self.free[index].1 += self.free.remove(index + 1).1;
        }
        if index > 0 && self.free[index - 1].0 + self.free[index - 1].1 == start {
            self.free[index - 1].1 += self.free.remove(index).1;
        }
    }
}

const INDEX_BITS: u32 = if usize::BITS > 32 { 32 } else { 20 };
const NEWEST: u32 = (usize::MAX >> INDEX_BITS) as u32;

pub(crate) struct Slots {
    first: usize,
    generations: Vec<u32>,
    used: Vec<bool>,
    vacant: Vec<u32>,
    limit: usize,
}

impl Slots {
    pub fn new(first: usize, limit: usize) -> Self {
        Self {
            first,
            generations: Vec::with_capacity(limit),
            used: Vec::with_capacity(limit),
            vacant: Vec::with_capacity(limit),
            limit,
        }
    }

    pub fn take(&mut self) -> Option<(usize, usize)> {
        let slot = match self.vacant.pop() {
            Some(slot) => slot as usize,
            None if self.generations.len() < self.limit => {
                self.generations.push(0);
                self.used.push(false);
                self.generations.len() - 1
            }
            None => return None,
        };
        self.generations[slot] = (self.generations[slot].wrapping_add(1) & NEWEST).max(1);
        self.used[slot] = true;
        let index = self.first + slot;
        Some((index, index | (self.generations[slot] as usize) << INDEX_BITS))
    }

    pub fn find(&self, id: usize) -> Option<usize> {
        let index = id & (usize::MAX >> (usize::BITS - INDEX_BITS));
        if index < self.first {
            return (id >> INDEX_BITS == 0).then_some(index);
        }
        let slot = index - self.first;
        let known = self.generations.get(slot).copied()? as usize == id >> INDEX_BITS;
        (known && self.used[slot]).then_some(index)
    }

    pub fn give(&mut self, index: usize) {
        if let Some(slot) = index.checked_sub(self.first) {
            self.used[slot] = false;
            self.vacant.push(slot as u32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_merge_again() {
        let mut ranges = Ranges::new(100);
        let places: Vec<_> = (0..10).filter_map(|_| ranges.take(10)).collect();
        assert_eq!(places.len(), 10);
        assert_eq!(ranges.take(1), None);
        for index in [3, 1, 2, 9, 0, 7, 8, 5, 4, 6] {
            ranges.give(places[index], 10);
        }
        assert_eq!(ranges.free, [(0, 100)]);
    }

    #[test]
    fn old_ids_are_refused() {
        let mut slots = Slots::new(5, 1);
        let (index, id) = slots.take().expect("room");
        assert_eq!((index, slots.find(id)), (5, Some(5)));
        assert!(slots.take().is_none());
        slots.give(index);
        assert_eq!(slots.find(id), None);
        let (_, next) = slots.take().expect("room");
        assert_ne!(id, next);
        assert_eq!(slots.find(4), Some(4));
    }
}
