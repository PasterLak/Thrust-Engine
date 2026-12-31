use crate::shot::Shot;
use crate::wire::{Reader, broken, put_varint};
use thrust_core::{Error, Result};

const MAGIC: [u8; 4] = *b"TRPL";
const VERSION: u8 = 1;
const WHOLE: u8 = 1;
const CHANGES: u8 = 2;
const COMMAND: u8 = 3;
const HASH: u8 = 4;

#[derive(Clone, Copy, Debug)]
pub struct ReplayDesc<'a> {
    pub protocol: u32,
    pub rate: f32,
    pub whole_every: u32,
    pub info: &'a [u8],
}

impl Default for ReplayDesc<'_> {
    fn default() -> Self {
        Self {
            protocol: 0,
            rate: 60.0,
            whole_every: 100,
            info: &[],
        }
    }
}

pub struct Recorder {
    bytes: Vec<u8>,
    body: Vec<u8>,
    last: Shot,
    now: Shot,
    whole_every: u32,
    since: u32,
}

impl Recorder {
    pub fn new(desc: &ReplayDesc<'_>) -> Self {
        let mut bytes = MAGIC.to_vec();
        bytes.push(VERSION);
        bytes.extend(desc.protocol.to_le_bytes());
        bytes.extend(desc.rate.to_bits().to_le_bytes());
        put_varint(&mut bytes, desc.info.len() as u32);
        bytes.extend_from_slice(desc.info);
        Self {
            bytes,
            body: Vec::new(),
            last: Shot::default(),
            now: Shot::default(),
            whole_every: desc.whole_every.max(1),
            since: 0,
        }
    }

    fn keep(&mut self, what: u8) {
        self.bytes.push(what);
        put_varint(&mut self.bytes, self.body.len() as u32);
        self.bytes.extend_from_slice(&self.body);
        self.body.clear();
    }

    pub fn shot(&mut self, shot: &Shot) {
        self.now.copy(shot);
        self.now.seal();
        let whole = self.since == 0;
        self.since = (self.since + 1) % self.whole_every;
        self.body.extend(shot.tick.to_le_bytes());
        if whole {
            self.last.clear(0);
        }
        self.now.write_since(&self.last, &mut self.body);
        self.keep(if whole { WHOLE } else { CHANGES });
        std::mem::swap(&mut self.now, &mut self.last);
    }

    pub fn command(&mut self, tick: u32, seat: u8, command: &[u8]) {
        self.body.extend(tick.to_le_bytes());
        self.body.push(seat);
        self.body.extend_from_slice(command);
        self.keep(COMMAND);
    }

    pub fn hash(&mut self, tick: u32, hash: u64) {
        self.body.extend(tick.to_le_bytes());
        self.body.extend(hash.to_le_bytes());
        self.keep(HASH);
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn clear_written(&mut self) {
        self.bytes.clear();
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Event<'a> {
    Command { tick: u32, seat: u8, bytes: &'a [u8] },
    Hash { tick: u32, hash: u64 },
}

#[derive(Clone, Copy)]
struct Chunk {
    what: u8,
    tick: u32,
    start: usize,
    end: usize,
}

pub struct Replay {
    bytes: Vec<u8>,
    protocol: u32,
    rate: f32,
    info: (usize, usize),
    shots: Vec<Chunk>,
    events: Vec<Chunk>,
    pair: [Shot; 2],
    spare: Shot,
    at: Option<usize>,
}

fn word(bytes: &[u8]) -> u32 {
    bytes
        .first_chunk()
        .map_or(0, |bytes: &[u8; 4]| u32::from_le_bytes(*bytes))
}

impl Replay {
    pub fn open(bytes: Vec<u8>) -> Result<Self> {
        let mut input = Reader::new(&bytes);
        if input.take(4)? != MAGIC || input.byte()? != VERSION {
            return Err(Error::new("net.replay", "this is not a replay of this version"));
        }
        let (protocol, rate) = (input.u32()?, f32::from_bits(input.u32()?));
        if !(1.0..=1000.0).contains(&rate) {
            return Err(broken());
        }
        let count = input.varint()? as usize;
        input.take(count)?;
        let start = bytes.len() - input.rest().len();
        let info = (start - count, start);
        let (mut shots, mut events) = (Vec::new(), Vec::new());
        let mut place = start;
        while let Some((what, size, head)) = chunk(&bytes[place..]) {
            let chunk = Chunk {
                what,
                tick: word(&bytes[place + head..]),
                start: place + head + 4,
                end: place + head + size,
            };
            place = chunk.end;
            match what {
                WHOLE | CHANGES => {
                    let ordered = shots.last().is_none_or(|last: &Chunk| last.tick < chunk.tick);
                    if !ordered || shots.is_empty() && what != WHOLE {
                        return Err(broken());
                    }
                    shots.push(chunk);
                }
                _ => events.push(chunk),
            }
        }
        Ok(Self {
            bytes,
            protocol,
            rate,
            info,
            shots,
            events,
            pair: [Shot::default(), Shot::default()],
            spare: Shot::default(),
            at: None,
        })
    }

    pub fn protocol(&self) -> u32 {
        self.protocol
    }

    pub fn rate(&self) -> f32 {
        self.rate
    }

    pub fn info(&self) -> &[u8] {
        &self.bytes[self.info.0..self.info.1]
    }

    pub fn span(&self) -> Option<(u32, u32)> {
        Some((self.shots.first()?.tick, self.shots.last()?.tick))
    }

    pub fn events(&self) -> impl Iterator<Item = Event<'_>> {
        self.events.iter().filter_map(|chunk| {
            let body = &self.bytes[chunk.start..chunk.end];
            let tick = chunk.tick;
            match chunk.what {
                COMMAND => {
                    let (seat, bytes) = body.split_first()?;
                    Some(Event::Command {
                        tick,
                        seat: *seat,
                        bytes,
                    })
                }
                HASH => Some(Event::Hash {
                    tick,
                    hash: u64::from_le_bytes(body.try_into().ok()?),
                }),
                _ => None,
            }
        })
    }

    fn step(&mut self, slot: usize) -> Result<()> {
        let chunk = self.shots[slot];
        let input = Reader::new(&self.bytes[chunk.start..chunk.end]);
        if chunk.what == WHOLE {
            self.spare.clear(0);
            self.pair[0].read_since(chunk.tick, &self.spare, input)?;
        } else {
            let [old, new] = &mut self.pair;
            old.read_since(chunk.tick, new, input)?;
        }
        self.pair.swap(0, 1);
        Ok(())
    }

    fn reach(&mut self, wanted: usize) -> Result<()> {
        let key = |slot: &usize| self.shots[*slot].what == WHOLE;
        let whole = (0..=wanted).rev().find(key).unwrap_or(0);
        let from = match self.at {
            Some(at) if at <= wanted && at >= whole => at + 1,
            _ => whole,
        };
        self.at = None;
        for slot in from..=wanted {
            self.step(slot)?;
        }
        self.at = Some(wanted);
        Ok(())
    }

    pub fn seen(&mut self, moment: f64) -> Result<Option<(&Shot, &Shot, f32)>> {
        if self.shots.is_empty() {
            return Ok(None);
        }
        let after = self.shots.partition_point(|shot| f64::from(shot.tick) <= moment);
        let after = after
            .clamp(1, self.shots.len().max(2) - 1)
            .min(self.shots.len() - 1);
        if self.at != Some(after) {
            if after > 0 && self.at != Some(after - 1) {
                self.reach(after - 1)?;
            }
            self.reach_next(after)?;
        }
        let [before, after] = &self.pair;
        let span = f64::from(after.tick.saturating_sub(before.tick)).max(1.0);
        let part = ((moment - f64::from(before.tick)) / span).clamp(0.0, 1.0);
        Ok(Some((before, after, part as f32)))
    }

    fn reach_next(&mut self, slot: usize) -> Result<()> {
        self.at = None;
        self.step(slot)?;
        if slot == 0 {
            let [before, after] = &mut self.pair;
            before.copy(after);
        }
        self.at = Some(slot);
        Ok(())
    }
}

fn chunk(bytes: &[u8]) -> Option<(u8, usize, usize)> {
    let mut input = Reader::new(bytes);
    let what = input.byte().ok()?;
    let size = input.varint().ok()? as usize;
    let rest = input.rest().len();
    let least = match what {
        WHOLE | CHANGES | COMMAND => 5,
        HASH => 12,
        _ => return None,
    };
    (size >= least && size <= rest).then_some((what, size, bytes.len() - rest))
}
