use crate::learn::{OUTSIDE, Pattern, WAYS};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use thrust_core::{Error, Random, Result};

const REGION: usize = 8;
const WIDEST: usize = 24;
const REPAIRS: usize = 4096;

struct Growth<'p> {
    pattern: &'p Pattern,
    width: usize,
    open: Vec<u64>,
    base: Vec<u64>,
    heat: Vec<u8>,
    failed: usize,
    left: Vec<u32>,
    changes: Vec<(u32, u64)>,
    waiting: Vec<u32>,
    queued: Vec<bool>,
    order: BinaryHeap<Reverse<(u32, u32, u32)>>,
    random: Random,
    work: u64,
}

fn bits(words: &[u64]) -> impl Iterator<Item = usize> + '_ {
    words.iter().enumerate().flat_map(|(index, word)| {
        let mut rest = *word;
        std::iter::from_fn(move || {
            let bit = rest.trailing_zeros() as usize;
            rest &= rest.wrapping_sub(1);
            (bit < 64).then_some(index * 64 + bit)
        })
    })
}

impl Growth<'_> {
    fn own(&self, place: usize) -> &[u64] {
        &self.open[place * self.pattern.words..][..self.pattern.words]
    }

    fn keep(&mut self, place: usize, allowed: &[u64]) -> bool {
        let words = self.pattern.words;
        let mut changed = false;
        for (index, allowed) in allowed.iter().enumerate() {
            let at = place * words + index;
            let old = self.open[at];
            if old & !allowed != 0 {
                self.changes.push((at as u32, old));
                self.open[at] = old & allowed;
                changed = true;
            }
        }
        if changed {
            self.count(place);
            if !self.queued[place] {
                self.queued[place] = true;
                self.waiting.push(place as u32);
            }
        }
        if self.left[place] == 0 {
            self.failed = place;
        }
        self.left[place] > 0
    }

    fn spread(&mut self) -> Result<bool> {
        let (words, width) = (self.pattern.words, self.width as i32);
        let height = (self.left.len() / self.width) as i32;
        let mut allowed = vec![0_u64; words];
        while let Some(place) = self.waiting.pop() {
            let place = place as usize;
            self.queued[place] = false;
            let (x, y) = (place as i32 % width, place as i32 / width);
            for (way, fits) in WAYS.iter().zip(&self.pattern.fits) {
                let (x, y) = (x + way[0], y + way[1]);
                if x < 0 || y < 0 || x >= width || y >= height {
                    continue;
                }
                allowed.fill(0);
                for kind in bits(&self.open[place * words..][..words]) {
                    let row = &fits[kind * words..][..words];
                    allowed.iter_mut().zip(row).for_each(|(all, row)| *all |= row);
                }
                self.work += u64::from(self.left[place]) * words as u64 + 1;
                if !self.keep((y * width + x) as usize, &allowed) {
                    self.waiting
                        .drain(..)
                        .for_each(|place| self.queued[place as usize] = false);
                    return Ok(false);
                }
            }
            if self.work > self.pattern.limits.work {
                let text = "this map takes too long, make it smaller or give a simpler sample";
                return Err(Error::new("patterns.limit", text));
            }
        }
        Ok(true)
    }

    fn undo(&mut self, changes: usize) {
        let words = self.pattern.words;
        while self.changes.len() > changes {
            let Some((at, old)) = self.changes.pop() else {
                return;
            };
            self.open[at as usize] = old;
            self.count(at as usize / words);
        }
    }

    fn count(&mut self, place: usize) {
        let left = self.own(place).iter().map(|word| word.count_ones()).sum();
        self.left[place] = left;
        if left > 1 {
            let noise = (self.random.next_u64() >> 32) as u32;
            self.order.push(Reverse((left, noise, place as u32)));
        }
    }

    fn only(&self, kind: usize) -> Vec<u64> {
        let mut allowed = vec![0; self.pattern.words];
        allowed[kind / 64] = 1 << (kind % 64);
        allowed
    }

    fn reopen(&mut self, middle: usize, reach: usize) {
        let words = self.pattern.words;
        let height = self.left.len() / self.width;
        let (x, y) = (middle % self.width, middle / self.width);
        for row in y.saturating_sub(reach)..(y + reach + 1).min(height) {
            for column in x.saturating_sub(reach)..(x + reach + 1).min(self.width) {
                let place = row * self.width + column;
                for at in place * words..(place + 1) * words {
                    if self.open[at] != self.base[at] {
                        self.changes.push((at as u32, self.open[at]));
                        self.open[at] = self.base[at];
                    }
                }
                self.count(place);
            }
        }
        let ring = reach + 1;
        for row in y.saturating_sub(ring)..(y + ring + 1).min(height) {
            for column in x.saturating_sub(ring)..(x + ring + 1).min(self.width) {
                let place = row * self.width + column;
                if !self.queued[place] {
                    self.queued[place] = true;
                    self.waiting.push(place as u32);
                }
            }
        }
    }

    fn repair(&mut self, place: usize, kind: usize) -> Result<bool> {
        self.undo(0);
        let mut others = self.only(kind);
        others.iter_mut().for_each(|word| *word = !*word);
        if self.keep(place, &others) && self.spread()? {
            return Ok(true);
        }
        let middle = self.failed;
        let region =
            middle / self.width / REGION * self.width.div_ceil(REGION) + middle % self.width / REGION;
        loop {
            self.undo(0);
            let heat = usize::from(self.heat[region]);
            let reach = 3 + self.random.index(heat.min(WIDEST) * 2 + 4);
            self.heat[region] = self.heat[region].saturating_add(1);
            self.reopen(middle, reach);
            if self.spread()? {
                return Ok(true);
            }
        }
    }

    fn choose(&mut self) -> Option<usize> {
        while let Some(Reverse((left, _, place))) = self.order.pop() {
            let now = self.left[place as usize];
            if now == left && now > 1 {
                return Some(place as usize);
            }
        }
        None
    }

    fn fill(&mut self) -> Result<bool> {
        let mut repairs = 0;
        while let Some(place) = self.choose() {
            let weights = &self.pattern.weights;
            let whole: f32 = bits(self.own(place)).map(|kind| weights[kind]).sum();
            let mut rest = self.random.unit() * whole;
            let mut chosen = None;
            for kind in bits(self.own(place)) {
                chosen = Some(kind);
                rest -= weights[kind];
                if rest < 0.0 {
                    break;
                }
            }
            let Some(kind) = chosen else { return Ok(false) };
            self.changes.clear();
            let only = self.only(kind);
            if !(self.keep(place, &only) && self.spread()?) {
                repairs += 1;
                if repairs > REPAIRS || !self.repair(place, kind)? {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }
}

impl Pattern {
    pub fn grow(&self, width: usize, height: usize, seed: u64, fixed: &[Option<u16>]) -> Result<Vec<u16>> {
        let (side, border) = (self.options.side, usize::from(self.options.edges));
        let count = width
            .checked_mul(height)
            .filter(|count| *count <= self.limits.cells);
        let count = count.ok_or_else(|| Error::new("patterns.limit", "this map is too large"))?;
        if !fixed.is_empty() && fixed.len() != count {
            let text = "the fixed cells have another size than the map";
            return Err(Error::new("patterns.size", text));
        }
        if width + 2 * border < side || height + 2 * border < side || count == 0 {
            return Err(Error::new(
                "patterns.size",
                "this map is smaller than one pattern",
            ));
        }
        let (across, down) = (width + 2 * border + 1 - side, height + 2 * border + 1 - side);
        let mut full = vec![u64::MAX; self.words];
        if !self.kinds.is_multiple_of(64) {
            full[self.words - 1] = (1 << (self.kinds % 64)) - 1;
        }
        let wanted = |x: usize, y: usize| {
            let outside = x < border || y < border || x >= width + border || y >= height + border;
            if outside {
                return Some(OUTSIDE);
            }
            let cell = (y - border) * width + x - border;
            fixed.get(cell).copied().flatten()
        };
        let area = side * side;
        let mut growth = Growth {
            pattern: self,
            width: across,
            open: Vec::with_capacity(across * down * self.words),
            base: Vec::new(),
            heat: vec![0; across.div_ceil(REGION) * down.div_ceil(REGION)],
            failed: 0,
            left: vec![self.kinds as u32; across * down],
            changes: Vec::new(),
            waiting: Vec::new(),
            queued: vec![false; across * down],
            order: BinaryHeap::new(),
            random: Random::new(seed),
            work: 0,
        };
        for _ in 0..across * down {
            growth.open.extend_from_slice(&full);
        }
        let mut allowed = vec![0; self.words];
        let mut good = true;
        for place in 0..across * down {
            allowed.fill(0);
            let own = |index: usize| wanted(place % across + index % side, place / across + index / side);
            for (kind, cells) in self.cells.chunks_exact(area).enumerate() {
                let fits = |(index, cell): (usize, &u16)| match own(index) {
                    Some(wanted) => wanted == *cell,
                    None => *cell != OUTSIDE,
                };
                if cells.iter().enumerate().all(fits) {
                    allowed[kind / 64] |= 1 << (kind % 64);
                }
            }
            good &= growth.keep(place, &allowed);
            growth.count(place);
        }
        let none = || {
            let text = "no map fits: the sample does not show how these cells can meet";
            Error::new("patterns.none", text)
        };
        if !good || !growth.spread()? {
            return Err(none());
        }
        growth.base.clone_from(&growth.open);
        if !growth.fill()? {
            return Err(none());
        }
        let cell = |index: usize| {
            let (x, y) = (index % width + border, index / width + border);
            let (left, up) = (x.min(across - 1), y.min(down - 1));
            let kind = bits(growth.own(up * across + left)).next().unwrap_or(0);
            self.cells[kind * area + (y - up) * side + x - left]
        };
        Ok((0..count).map(cell).collect())
    }
}
