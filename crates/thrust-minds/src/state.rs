pub const LEVELS: usize = 12;

const TIMER: usize = LEVELS;
const DEED: usize = LEVELS + 1;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct State(pub [u32; LEVELS + 2]);

impl State {
    pub(crate) fn branch(&self, level: usize) -> usize {
        (self.0[level] & 0xffff) as usize
    }

    pub(crate) fn count(&self, level: usize) -> u32 {
        self.0[level] >> 16
    }

    pub(crate) fn set_count(&mut self, level: usize, count: u32) {
        self.0[level] = (self.0[level] & 0xffff) | (count.min(0xffff) << 16);
    }

    pub(crate) fn enter(&mut self, level: usize, branch: usize, count: u32) {
        self.0[level] = (branch as u32 & 0xffff) | (count.min(0xffff) << 16);
        self.0[level + 1..LEVELS].fill(0);
        self.0[TIMER] = 0;
    }

    pub(crate) fn timer(&self) -> f32 {
        f32::from_bits(self.0[TIMER])
    }

    pub(crate) fn set_timer(&mut self, seconds: f32) {
        self.0[TIMER] = seconds.to_bits();
    }

    pub(crate) fn deed(&self) -> usize {
        self.0[DEED] as usize
    }

    pub(crate) fn set_deed(&mut self, deed: usize) {
        self.0[DEED] = deed as u32;
    }
}
