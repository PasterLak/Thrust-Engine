use crate::{Link, PACKET_BYTES};
use thrust_core::Random;
use thrust_core::Result;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Weather {
    pub delay: f32,
    pub jitter: f32,
    pub loss: f32,
    pub doubled: f32,
}

struct Late<A> {
    due: f64,
    to: A,
    bytes: Vec<u8>,
}

pub struct Storm<L: Link> {
    link: L,
    weather: Weather,
    random: Random,
    now: f64,
    late: Vec<Late<L::Address>>,
    spare: Vec<Vec<u8>>,
}

impl<L: Link> Storm<L> {
    pub fn new(link: L, weather: Weather, seed: u64) -> Self {
        Self {
            link,
            weather,
            random: Random::new(seed),
            now: 0.0,
            late: Vec::new(),
            spare: Vec::new(),
        }
    }

    pub fn change(&mut self, weather: Weather) {
        self.weather = weather;
    }

    pub fn inner(&self) -> &L {
        &self.link
    }
}

impl<L: Link> Link for Storm<L> {
    type Address = L::Address;

    fn origin(&self, address: L::Address) -> u64 {
        self.link.origin(address)
    }

    fn pass_time(&mut self, now: f64) {
        self.now = now;
        self.link.pass_time(now);
        let mut slot = 0;
        while slot < self.late.len() {
            if self.late[slot].due > now {
                slot += 1;
                continue;
            }
            let ready = self.late.swap_remove(slot);
            let _ = self.link.send(ready.to, &ready.bytes);
            self.spare.push(ready.bytes);
        }
    }

    fn send(&mut self, to: Self::Address, bytes: &[u8]) -> Result<()> {
        let copies = 1 + u32::from(self.random.unit() < self.weather.doubled);
        for _ in 0..copies {
            if self.random.unit() < self.weather.loss {
                continue;
            }
            let mut kept = self
                .spare
                .pop()
                .unwrap_or_else(|| Vec::with_capacity(PACKET_BYTES));
            kept.clear();
            kept.extend_from_slice(bytes);
            let wait = self.weather.delay + self.weather.jitter * self.random.unit();
            self.late.push(Late {
                due: self.now + f64::from(wait),
                to,
                bytes: kept,
            });
        }
        Ok(())
    }

    fn receive(&mut self, into: &mut [u8]) -> Result<Option<(Self::Address, usize)>> {
        self.link.receive(into)
    }
}
