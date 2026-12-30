use std::hash::{BuildHasher, Hash, RandomState};

const MOST_ORIGINS: usize = 256;
const EACH_A_SECOND: f64 = 20.0;
const EACH_AT_ONCE: f64 = 20.0;
const ALL_A_SECOND: f64 = 200.0;
const ALL_AT_ONCE: f64 = 50.0;
const FOR_STRANGERS: f64 = ALL_AT_ONCE / 2.0;
const PERIOD: f64 = 8.0;

struct Bucket {
    left: f64,
    filled: f64,
}

impl Bucket {
    fn fill(&mut self, now: f64, rate: f64, most: f64) {
        self.left = (self.left + (now - self.filled).max(0.0) * rate).min(most);
        self.filled = now;
    }

    fn take(&mut self, least: f64) -> bool {
        let takes = self.left >= least;
        if takes {
            self.left -= 1.0;
        }
        takes
    }
}

pub(crate) struct Shares {
    secret: RandomState,
    strangers: Bucket,
    proven: Bucket,
    origins: Vec<(u64, Bucket)>,
}

impl Shares {
    pub fn new() -> Self {
        let full = || Bucket {
            left: ALL_AT_ONCE,
            filled: 0.0,
        };
        Self {
            secret: RandomState::new(),
            strangers: full(),
            proven: full(),
            origins: Vec::new(),
        }
    }

    fn cookie_of(&self, address: &impl Hash, period: u64) -> u64 {
        self.secret.hash_one((address, period, "cookie"))
    }

    pub fn cookie(&self, now: f64, address: &impl Hash) -> u64 {
        self.cookie_of(address, (now / PERIOD) as u64)
    }

    pub fn is_proven(&self, now: f64, address: &impl Hash, cookie: u64) -> bool {
        let period = (now / PERIOD) as u64;
        [period, period.saturating_sub(1)]
            .iter()
            .any(|period| self.cookie_of(address, *period) == cookie)
    }

    pub fn take_stranger(&mut self, now: f64) -> bool {
        self.strangers.fill(now, ALL_A_SECOND, ALL_AT_ONCE);
        self.strangers.take(FOR_STRANGERS)
    }

    pub fn take_proven(&mut self, now: f64, origin: u64) -> bool {
        self.proven.fill(now, ALL_A_SECOND, ALL_AT_ONCE);
        let place = self.origins.iter().position(|(known, _)| *known == origin);
        let place = place.unwrap_or_else(|| {
            if self.origins.len() >= MOST_ORIGINS {
                self.origins.retain_mut(|(_, bucket)| {
                    bucket.fill(now, EACH_A_SECOND, EACH_AT_ONCE);
                    bucket.left < EACH_AT_ONCE
                });
            }
            let bucket = Bucket {
                left: EACH_AT_ONCE,
                filled: now,
            };
            self.origins.push((origin, bucket));
            self.origins.len() - 1
        });
        if place >= MOST_ORIGINS {
            self.origins.truncate(MOST_ORIGINS);
            return false;
        }
        let bucket = &mut self.origins[place].1;
        bucket.fill(now, EACH_A_SECOND, EACH_AT_ONCE);
        self.proven.left >= 1.0 && bucket.take(1.0) && self.proven.take(1.0)
    }
}
