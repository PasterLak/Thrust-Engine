use std::ops::Range;

pub(crate) struct Spans {
    free: Vec<Range<u32>>,
    size: u32,
}

impl Spans {
    pub fn new(size: u32) -> Self {
        Self {
            free: std::iter::once(0..size).filter(|span| !span.is_empty()).collect(),
            size,
        }
    }

    pub fn size(&self) -> u32 {
        self.size
    }

    pub fn grow(&mut self, size: u32) {
        let old = std::mem::replace(&mut self.size, size);
        self.give(old..size);
    }

    pub fn take(&mut self, len: u32) -> Option<Range<u32>> {
        if len == 0 {
            return Some(0..0);
        }
        let place = (0..self.free.len())
            .filter(|&place| self.free[place].end - self.free[place].start >= len)
            .min_by_key(|&place| self.free[place].end - self.free[place].start)?;
        let span = &mut self.free[place];
        let taken = span.start..span.start + len;
        span.start = taken.end;
        if span.start == span.end {
            self.free.remove(place);
        }
        Some(taken)
    }

    pub fn give(&mut self, span: Range<u32>) {
        if span.is_empty() {
            return;
        }
        let place = self.free.partition_point(|other| other.start < span.start);
        let mut span = span;
        if place < self.free.len() && self.free[place].start == span.end {
            span.end = self.free.remove(place).end;
        }
        if place > 0 && self.free[place - 1].end == span.start {
            self.free[place - 1].end = span.end;
        } else {
            self.free.insert(place, span);
        }
    }

    pub fn used(&self) -> u32 {
        self.size - self.free.iter().map(|span| span.end - span.start).sum::<u32>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returned_spans_join_their_neighbours() {
        let mut spans = Spans::new(100);
        let taken: Vec<_> = (0..4).filter_map(|_| spans.take(25)).collect();
        assert_eq!(taken.len(), 4);
        assert_eq!(spans.take(1), None);
        for place in [1, 3, 0, 2] {
            spans.give(taken[place].clone());
        }
        assert_eq!(spans.take(100), Some(0..100));
    }

    #[test]
    fn the_smallest_hole_that_fits_is_used() {
        let mut spans = Spans::new(100);
        let first = spans.take(40).unwrap_or_default();
        spans.take(5);
        let small = spans.take(10).unwrap_or_default();
        spans.take(5);
        spans.give(first);
        spans.give(small.clone());
        assert_eq!(spans.take(10), Some(small));
        assert_eq!(spans.used(), 20);
    }

    #[test]
    fn growing_adds_room_at_the_end() {
        let mut spans = Spans::new(8);
        spans.take(6);
        assert_eq!(spans.take(4), None);
        spans.grow(16);
        assert_eq!(spans.take(10), Some(6..16));
        assert_eq!(spans.size(), 16);
    }

    #[test]
    fn random_use_never_hands_out_a_place_twice() {
        let mut spans = Spans::new(4096);
        let mut held: Vec<Range<u32>> = Vec::new();
        let mut seed = 7u32;
        for _ in 0..5000 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            if seed >> 31 == 0 || held.is_empty() {
                if let Some(span) = spans.take(1 + (seed >> 8) % 60) {
                    assert!(
                        held.iter()
                            .all(|other| other.end <= span.start || span.end <= other.start)
                    );
                    held.push(span);
                }
            } else {
                let place = (seed >> 8) as usize % held.len();
                spans.give(held.swap_remove(place));
            }
        }
        assert_eq!(
            spans.used(),
            held.iter().map(|span| span.len() as u32).sum::<u32>()
        );
    }
}
