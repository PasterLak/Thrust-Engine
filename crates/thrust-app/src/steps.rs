use std::ops::Range;
use thrust_core::{Error, Result};

const MOST: u32 = 8;

#[derive(Clone, Copy, Debug)]
pub struct Steps {
    rate: f64,
    due: f64,
    next: u64,
    most: u32,
    lost: u64,
}

impl Steps {
    pub fn new(rate: f32) -> Result<Self> {
        if !(rate.is_finite() && rate > 0.0) {
            return Err(Error::new("app.rate", format_args!("{rate} steps a second")));
        }
        Ok(Self {
            rate: f64::from(rate),
            due: 0.0,
            next: 0,
            most: MOST,
            lost: 0,
        })
    }

    #[must_use]
    pub fn with_most(mut self, most: u32) -> Self {
        self.most = most.max(1);
        self
    }

    pub fn advance(&mut self, delta: f32) -> Range<u64> {
        if delta.is_finite() {
            self.due += f64::from(delta.max(0.0)) * self.rate;
        }
        let whole = self.due.floor();
        self.due -= whole;
        let whole = whole as u64;
        let count = whole.min(u64::from(self.most));
        self.lost += whole - count;
        self.skip(count)
    }

    pub fn skip(&mut self, count: u64) -> Range<u64> {
        let first = self.next;
        self.next += count;
        first..self.next
    }

    pub(crate) fn cut(&mut self, next: u64) {
        self.next = next;
    }

    pub fn part(&self) -> f32 {
        self.due as f32
    }

    pub fn seconds(&self) -> f32 {
        (1.0 / self.rate) as f32
    }

    pub fn until_next(&self) -> f64 {
        (1.0 - self.due) / self.rate
    }

    pub fn done(&self) -> u64 {
        self.next
    }

    pub fn lost(&self) -> u64 {
        self.lost
    }
}
