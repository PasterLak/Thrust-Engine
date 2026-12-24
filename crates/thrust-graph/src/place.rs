use crate::compile::Span;

pub(crate) const MOST: usize = 64;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Block {
    pub bytes: u64,
    pub alignment: u64,
    pub offset: Option<u64>,
    pub used: bool,
    conflicts: u64,
}

impl Block {
    pub fn new(bytes: u64, alignment: u64) -> Self {
        Self {
            bytes,
            alignment,
            offset: None,
            used: false,
            conflicts: 0,
        }
    }

    pub fn forget(&mut self) {
        *self = Self::new(self.bytes, self.alignment);
    }

    fn overlaps(&self, other: &Self) -> bool {
        match (self.offset, other.offset) {
            (Some(a), Some(b)) => a < b + other.bytes && b < a + self.bytes,
            _ => false,
        }
    }
}

pub(crate) fn include(blocks: &mut [Block], spans: &[Span]) {
    for a in spans {
        blocks[a.transient as usize].used = true;
        for b in spans.iter().filter(|b| a.first <= b.last && b.first <= a.last) {
            if a.transient != b.transient {
                blocks[a.transient as usize].conflicts |= 1 << b.transient;
            }
        }
    }
}

pub(crate) fn is_valid(blocks: &[Block]) -> bool {
    blocks.iter().enumerate().all(|(index, block)| {
        !block.used
            || block.offset.is_some()
                && blocks[..index]
                    .iter()
                    .enumerate()
                    .all(|(other, earlier)| block.conflicts & 1 << other == 0 || !block.overlaps(earlier))
    })
}

pub(crate) fn arrange(blocks: &mut [Block]) -> u64 {
    let mut order: Vec<usize> = (0..blocks.len()).filter(|index| blocks[*index].used).collect();
    order.sort_by_key(|index| std::cmp::Reverse(blocks[*index].bytes));
    for block in blocks.iter_mut() {
        block.offset = None;
    }
    let mut total = 0;
    for index in order {
        let block = blocks[index];
        let mut taken: Vec<(u64, u64)> = blocks
            .iter()
            .enumerate()
            .filter(|(other, _)| block.conflicts & 1 << other != 0)
            .filter_map(|(_, other)| other.offset.map(|offset| (offset, offset + other.bytes)))
            .collect();
        taken.sort_unstable();
        let mut offset = 0u64;
        for (start, end) in taken {
            if offset + block.bytes <= start {
                break;
            }
            offset = offset.max(end.next_multiple_of(block.alignment));
        }
        blocks[index].offset = Some(offset);
        total = total.max(offset + block.bytes);
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_core::Random;

    fn span(transient: u8, first: u16, last: u16) -> Span {
        Span {
            transient,
            first,
            last,
        }
    }

    #[test]
    fn images_that_never_meet_share_memory() {
        let mut blocks = [Block::new(100, 1), Block::new(80, 1), Block::new(50, 1)];
        include(&mut blocks, &[span(0, 0, 1), span(1, 2, 3), span(2, 1, 2)]);
        assert!(!is_valid(&blocks));
        assert_eq!(arrange(&mut blocks), 150);
        assert!(is_valid(&blocks));
    }

    #[test]
    fn a_second_plan_adds_its_conflicts_and_then_nothing_moves() {
        let mut blocks = [Block::new(100, 1), Block::new(100, 1)];
        let plans = [[span(0, 0, 0), span(1, 1, 1)], [span(0, 0, 1), span(1, 1, 2)]];
        include(&mut blocks, &plans[0]);
        assert_eq!(arrange(&mut blocks), 100);
        include(&mut blocks, &plans[1]);
        assert!(!is_valid(&blocks));
        assert_eq!(arrange(&mut blocks), 200);
        include(&mut blocks, &plans[0]);
        assert!(is_valid(&blocks));
    }

    #[test]
    fn an_unused_image_takes_no_memory() {
        let mut blocks = [Block::new(100, 1), Block::new(70, 1)];
        include(&mut blocks, &[span(1, 0, 0)]);
        assert_eq!(arrange(&mut blocks), 70);
        assert_eq!(blocks[0].offset, None);
        assert!(is_valid(&blocks));
    }

    #[test]
    fn random_placements_are_aligned_and_valid() {
        let mut random = Random::new(3);
        for _ in 0..200 {
            let mut pick = |limit: u64| random.next_u64() % limit;
            let mut blocks: Vec<_> = (0..20)
                .map(|_| Block::new(1 + pick(5000), 1 << pick(9)))
                .collect();
            let spans: Vec<_> = (0..20)
                .map(|index| {
                    let first = pick(12) as u16;
                    span(index, first, first + pick(5) as u16)
                })
                .collect();
            include(&mut blocks, &spans);
            let total = arrange(&mut blocks);
            assert!(is_valid(&blocks));
            assert!(blocks.iter().all(|block| {
                let offset = block.offset.unwrap();
                offset % block.alignment == 0 && offset + block.bytes <= total
            }));
        }
    }
}
