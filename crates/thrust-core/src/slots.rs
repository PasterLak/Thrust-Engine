const INDEX_BITS: u32 = if usize::BITS > 32 { 32 } else { 20 };
const NEWEST: u32 = (usize::MAX >> INDEX_BITS) as u32;

pub struct Slots {
    first: usize,
    generations: Vec<u32>,
    used: Vec<bool>,
    vacant: Vec<u32>,
    highest: usize,
    limit: usize,
}

fn index(id: usize) -> usize {
    id & (usize::MAX >> (usize::BITS - INDEX_BITS))
}

impl Slots {
    pub fn new(first: usize, limit: usize) -> Self {
        Self {
            first,
            generations: Vec::with_capacity(limit),
            used: Vec::with_capacity(limit),
            vacant: Vec::with_capacity(limit),
            highest: 0,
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
        self.highest = self.highest.max(slot + 1);
        let id = (self.first + slot) | (self.generations[slot] as usize) << INDEX_BITS;
        Some((slot, id))
    }

    pub fn find(&self, id: usize) -> Option<usize> {
        let slot = index(id).checked_sub(self.first)?;
        let known = self.generations.get(slot).copied()? as usize == id >> INDEX_BITS;
        (known && self.used[slot]).then_some(slot)
    }

    pub fn place(&self, id: usize) -> Option<usize> {
        if id < self.first {
            return Some(id);
        }
        self.find(id).map(|slot| self.first + slot)
    }

    pub fn is_live(&self, id: usize) -> bool {
        index(id) >= self.first
    }

    pub fn give(&mut self, slot: usize) {
        self.used[slot] = false;
        self.vacant.push(slot as u32);
        while self.highest > 0 && !self.used[self.highest - 1] {
            self.highest -= 1;
        }
    }

    pub fn release(&mut self, place: usize) {
        if let Some(slot) = place.checked_sub(self.first) {
            self.give(slot);
        }
    }

    pub fn first(&self) -> usize {
        self.first
    }

    pub fn highest(&self) -> usize {
        self.highest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_are_reused_but_old_ids_stay_dead() {
        let mut slots = Slots::new(10, 2);
        let (first, a) = slots.take().unwrap();
        let (_, b) = slots.take().unwrap();
        assert!(slots.take().is_none());
        assert_eq!(
            (slots.find(a), slots.find(b), slots.highest()),
            (Some(0), Some(1), 2)
        );
        slots.give(first);
        assert_eq!((slots.find(a), slots.highest()), (None, 2));
        let (_, c) = slots.take().unwrap();
        assert_eq!((slots.find(a), slots.find(c)), (None, Some(0)));
        assert_ne!(a, c);
        slots.give(1);
        slots.give(0);
        assert_eq!(slots.highest(), 0);
        assert_eq!((slots.find(3), slots.find(10)), (None, None));
    }

    #[test]
    fn loaded_ids_are_their_own_place() {
        let mut slots = Slots::new(5, 1);
        let (slot, id) = slots.take().unwrap();
        assert_eq!(
            (slots.place(4), slots.place(id), slots.place(5)),
            (Some(4), Some(5), None)
        );
        assert!(slots.is_live(id) && !slots.is_live(4));
        slots.release(4);
        assert_eq!(slots.place(id), Some(5));
        slots.release(5);
        assert_eq!((slot, slots.place(id)), (0, None));
    }
}
