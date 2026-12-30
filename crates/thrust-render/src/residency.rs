const MAX_LEVELS: usize = 8;
const MEMORY_FRAMES: u32 = 90;
const REFUSED_FRAMES: u32 = 120;

pub(crate) struct Need {
    bytes: [u64; MAX_LEVELS],
    source_side: u32,
    finest: u32,
    tail: u32,
    resident: u32,
    wanted: u32,
    seen: u32,
    loading: bool,
    refused_until: u32,
    unreadable: bool,
}

impl Need {
    pub fn new(tail: u32, bytes: impl Iterator<Item = u64>, source_side: u32, limit: u64) -> Self {
        let mut levels = [0; MAX_LEVELS];
        for (level, size) in levels.iter_mut().zip(bytes) {
            *level = size;
        }
        Self {
            bytes: levels,
            source_side,
            finest: levels.iter().position(|size| *size <= limit).unwrap_or(0) as u32,
            tail,
            resident: tail,
            wanted: tail,
            seen: 0,
            loading: false,
            refused_until: 0,
            unreadable: false,
        }
    }

    pub fn keep_tail(&mut self) {
        self.finest = self.tail;
    }

    fn cost(&self, mip: u32) -> u64 {
        if mip >= self.tail {
            0
        } else {
            self.bytes[(mip as usize).min(MAX_LEVELS - 1)]
        }
    }

    fn target(&self, bias: u32) -> u32 {
        (self.wanted + bias).min(self.tail)
    }
}

pub(crate) struct Residency {
    needs: Vec<Need>,
    budget: u64,
    bias: u32,
    frame: u32,
}

impl Residency {
    pub fn new(needs: Vec<Need>) -> Self {
        Self {
            needs,
            budget: 0,
            bias: 0,
            frame: 0,
        }
    }

    pub fn budget(&self) -> u64 {
        self.budget
    }

    pub fn set_budget(&mut self, bytes: u64) {
        self.budget = bytes;
        self.bias = 0;
        for need in &mut self.needs {
            need.refused_until = 0;
        }
    }

    pub fn tail(&self, index: usize) -> u32 {
        self.needs[index].tail
    }

    pub fn side(&self, index: usize, mip: u32) -> u32 {
        self.needs[index].source_side >> mip
    }

    pub fn resident_bytes(&self) -> u64 {
        self.needs.iter().map(|need| need.cost(need.resident)).sum()
    }

    pub fn observe(&mut self, index: usize, mip: Option<u32>) {
        let need = &mut self.needs[index];
        let mip = mip.unwrap_or(need.tail).max(need.finest).min(need.tail);
        if mip <= need.wanted || self.frame.wrapping_sub(need.seen) > MEMORY_FRAMES {
            need.wanted = mip;
            need.seen = self.frame;
        }
    }

    pub fn advance(&mut self) {
        self.frame = self.frame.wrapping_add(1);
        let total = |bias: u32| -> u64 { self.needs.iter().map(|need| need.cost(need.target(bias))).sum() };
        let (high, low) = (self.budget / 100 * 90, self.budget / 100 * 75);
        while self.bias < MAX_LEVELS as u32 && total(self.bias) > high {
            self.bias += 1;
        }
        if self.bias > 0 && total(self.bias - 1) < low {
            self.bias -= 1;
        }
    }

    fn lacking(&self, need: &Need) -> bool {
        !need.loading
            && !need.unreadable
            && need.resident > need.target(self.bias)
            && need.refused_until <= self.frame
    }

    pub fn satisfied(&self) -> bool {
        !self.needs.iter().any(|need| self.lacking(need))
    }

    pub fn next_request(&mut self) -> Option<(usize, u32)> {
        let bias = self.bias;
        let gap = |need: &Need| need.resident - need.target(bias);
        let (index, _) = self
            .needs
            .iter()
            .enumerate()
            .filter(|(_, need)| self.lacking(need))
            .max_by_key(|(_, need)| gap(need))?;
        let need = &mut self.needs[index];
        need.loading = true;
        Some((index, need.source_side >> need.target(bias)))
    }

    pub fn adopt(&mut self, index: usize, side: u32) -> u32 {
        let need = &mut self.needs[index];
        need.loading = false;
        need.resident = (need.source_side / side).ilog2();
        need.resident
    }

    pub fn release(&mut self, index: usize) {
        self.needs[index].resident = self.needs[index].tail;
    }

    pub fn refuse(&mut self, index: usize) {
        self.needs[index].loading = false;
        self.needs[index].refused_until = self.frame + REFUSED_FRAMES;
    }

    pub fn give_up(&mut self, index: usize) {
        self.needs[index].loading = false;
        self.needs[index].unreadable = true;
    }

    pub fn victim(&self, asking: usize) -> Option<usize> {
        let surplus = |need: &Need| need.target(self.bias).saturating_sub(need.resident);
        self.needs
            .iter()
            .enumerate()
            .filter(|(index, need)| *index != asking && !need.loading && surplus(need) > 0)
            .max_by_key(|(_, need)| (surplus(need), self.frame.wrapping_sub(need.seen)))
            .map(|(index, _)| index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn residency(count: usize, budget: u64) -> Residency {
        let need = |_| Need::new(3, [1000, 250, 60, 15].into_iter(), 1024, 1000);
        let mut residency = Residency::new((0..count).map(need).collect());
        residency.set_budget(budget);
        residency
    }

    #[test]
    fn the_largest_gap_loads_first_and_only_once() {
        let mut residency = residency(3, 100_000);
        residency.observe(0, Some(2));
        residency.observe(2, Some(0));
        residency.advance();
        assert_eq!(residency.next_request(), Some((2, 1024)));
        assert_eq!(residency.next_request(), Some((0, 256)));
        assert_eq!(residency.next_request(), None);
        assert_eq!(residency.adopt(2, 1024), 0);
        assert_eq!(residency.resident_bytes(), 1000);
    }

    #[test]
    fn a_small_budget_lowers_every_texture_instead_of_failing() {
        let mut residency = residency(4, 1200);
        for index in 0..4 {
            residency.observe(index, Some(0));
        }
        residency.advance();
        assert_eq!(residency.next_request(), Some((3, 512)));
    }

    #[test]
    fn an_unreadable_texture_is_asked_for_once_and_keeps_its_tail() {
        let mut residency = residency(2, 100_000);
        residency.observe(0, Some(0));
        residency.advance();
        assert_eq!(residency.next_request(), Some((0, 1024)));
        residency.give_up(0);
        for _ in 0..REFUSED_FRAMES * 2 {
            residency.observe(0, Some(0));
            residency.advance();
            assert_eq!(residency.next_request(), None);
            assert!(residency.satisfied());
        }
        residency.observe(1, Some(0));
        assert_eq!(residency.next_request(), Some((1, 1024)));
    }

    #[test]
    fn unseen_textures_are_evicted_after_a_delay() {
        let mut residency = residency(2, 100_000);
        residency.observe(0, Some(0));
        residency.advance();
        residency.next_request();
        residency.adopt(0, 1024);
        assert_eq!(residency.victim(1), None);
        for _ in 0..MEMORY_FRAMES + 2 {
            residency.observe(0, None);
            residency.advance();
        }
        assert_eq!(residency.victim(1), Some(0));
        residency.release(0);
        assert!(residency.satisfied());
    }
}
