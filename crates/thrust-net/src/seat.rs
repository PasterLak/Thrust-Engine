use crate::MOST_COMMAND_BYTES;
use crate::wire::{Reader, broken};
use thrust_core::Result;

pub(crate) const KEPT: usize = 128;
const SAME: u8 = 255;
const MOST_LISTED: usize = 900;

pub(crate) struct Seat<A> {
    pub address: Option<A>,
    pub salt: Option<u64>,
    pub met: bool,
    pub known: u32,
    pub confirmed: u32,
    pub tick: u32,
    pub lead: f32,
    pub trip: f32,
    pub stamp: u16,
    pub proof: (u32, u64),
    pub heard: f64,
    used: Vec<Vec<u8>>,
}

impl<A> Seat<A> {
    pub fn new(address: Option<A>) -> Self {
        Self {
            address,
            salt: None,
            met: false,
            known: 0,
            confirmed: 0,
            tick: 0,
            lead: 0.0,
            trip: 0.0,
            stamp: 0,
            proof: (0, 0),
            heard: 0.0,
            used: (0..KEPT)
                .map(|_| Vec::with_capacity(MOST_COMMAND_BYTES))
                .collect(),
        }
    }

    pub fn used(&self, tick: u32) -> &[u8] {
        &self.used[tick as usize % KEPT]
    }

    pub fn next(&mut self) -> &mut Vec<u8> {
        self.known += 1;
        let slot = &mut self.used[self.known as usize % KEPT];
        slot.clear();
        slot
    }

    pub fn guess(&mut self, tick: u32) {
        if tick > self.known {
            self.copy(self.known, tick);
        }
    }

    fn copy(&mut self, from: u32, to: u32) {
        let (from, to) = (from as usize % KEPT, to as usize % KEPT);
        if let Ok([from, to]) = self.used.get_disjoint_mut([from, to]) {
            to.clear();
            to.extend_from_slice(from);
        }
    }

    pub fn list(&self, confirmed: u32, out: &mut Vec<u8>) {
        let first = confirmed + 1;
        out.extend(first.to_le_bytes());
        let place = out.len();
        out.push(0);
        for tick in first..=self.known {
            let bytes = self.used(tick);
            if out.len() - place + bytes.len() > MOST_LISTED || out[place] == KEPT as u8 {
                break;
            }
            if tick > first && self.used(tick - 1) == bytes {
                out.push(SAME);
            } else {
                out.push(bytes.len() as u8);
                out.extend_from_slice(bytes);
            }
            out[place] += 1;
        }
    }

    pub fn read(&mut self, packet: &mut Reader<'_>, stepped: u32, limit: u32) -> Result<Option<u32>> {
        let (first, count) = (packet.u32()?, packet.byte()?);
        let (mut last, mut wrong): (Option<&[u8]>, _) = (None, None);
        for tick in (0..u32::from(count)).map(|step| first.saturating_add(step)) {
            let size = packet.byte()?;
            let bytes = if size == SAME {
                last.ok_or_else(broken)?
            } else if usize::from(size) <= MOST_COMMAND_BYTES {
                packet.take(usize::from(size))?
            } else {
                return Err(broken());
            };
            last = Some(bytes);
            if tick != self.known + 1 || tick > limit {
                continue;
            }
            self.known = tick;
            let slot = &mut self.used[tick as usize % KEPT];
            if tick <= stepped && slot != bytes {
                wrong = wrong.or(Some(tick));
            }
            slot.clear();
            slot.extend_from_slice(bytes);
        }
        Ok(wrong)
    }
}
