use crate::wire::{Reader, broken, put_varint};
use thrust_core::Result;

pub const MOST_RECORDS: usize = 4096;
pub const MOST_RECORD_BYTES: usize = 256;

const GONE: u32 = 0;
const FRESH: u32 = 1;
const CHANGED: u32 = 2;
const END: u32 = 3;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Quantum(pub f32);

impl Quantum {
    pub fn code(self, value: f32) -> i32 {
        (value / self.0).round() as i32
    }

    pub fn value(self, code: i32) -> f32 {
        code as f32 * self.0
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Entry {
    id: u32,
    kind: u8,
    start: u32,
    count: u32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Record<'a> {
    pub id: u32,
    pub kind: u8,
    pub bytes: &'a [u8],
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Shot {
    pub tick: u32,
    entries: Vec<Entry>,
    bytes: Vec<u8>,
}

impl Shot {
    pub fn clear(&mut self, tick: u32) {
        self.tick = tick;
        self.entries.clear();
        self.bytes.clear();
    }

    pub fn put(&mut self, id: u32, kind: u8, bytes: &[u8]) -> bool {
        if self.entries.len() >= MOST_RECORDS || bytes.len() > MOST_RECORD_BYTES {
            return false;
        }
        self.entries.push(Entry {
            id,
            kind,
            start: self.bytes.len() as u32,
            count: bytes.len() as u32,
        });
        self.bytes.extend_from_slice(bytes);
        true
    }

    pub(crate) fn copy(&mut self, other: &Shot) {
        self.tick = other.tick;
        self.entries.clone_from(&other.entries);
        self.bytes.clone_from(&other.bytes);
    }

    pub(crate) fn seal(&mut self) {
        self.entries.sort_unstable_by_key(|entry| (entry.id, entry.start));
        self.entries.dedup_by_key(|entry| entry.id);
    }

    fn record(&self, entry: &Entry) -> Record<'_> {
        Record {
            id: entry.id,
            kind: entry.kind,
            bytes: &self.bytes[entry.start as usize..][..entry.count as usize],
        }
    }

    pub fn records(&self) -> impl ExactSizeIterator<Item = Record<'_>> {
        self.entries.iter().map(|entry| self.record(entry))
    }

    pub fn find(&self, id: u32) -> Option<Record<'_>> {
        let slot = self.entries.binary_search_by_key(&id, |entry| entry.id).ok()?;
        Some(self.record(&self.entries[slot]))
    }

    pub(crate) fn write_since(&self, base: &Shot, out: &mut Vec<u8>) {
        let mut last = 0;
        let mut head = |out: &mut Vec<u8>, id: u32, what: u32| {
            out.push(what as u8);
            put_varint(out, id.wrapping_sub(last));
            last = id;
        };
        let (mut old, mut new) = (base.records().peekable(), self.records().peekable());
        loop {
            let known = old.next_if(|old| new.peek().is_none_or(|new| old.id <= new.id));
            let Some(known) = known else {
                let Some(fresh) = new.next() else {
                    break;
                };
                head(out, fresh.id, FRESH);
                write_whole(&fresh, out);
                continue;
            };
            let Some(now) = new.next_if(|new| new.id == known.id) else {
                head(out, known.id, GONE);
                continue;
            };
            if now == known {
                continue;
            }
            if now.kind != known.kind || now.bytes.len() != known.bytes.len() {
                head(out, now.id, FRESH);
                write_whole(&now, out);
                continue;
            }
            head(out, now.id, CHANGED);
            for (now, known) in now.bytes.chunks(8).zip(known.bytes.chunks(8)) {
                let place = out.len();
                out.push(0);
                for (bit, (now, known)) in now.iter().zip(known).enumerate() {
                    if now != known {
                        out[place] |= 1 << bit;
                        out.push(*now);
                    }
                }
            }
        }
        out.push(END as u8);
    }

    pub(crate) fn read_since(&mut self, tick: u32, base: &Shot, mut input: Reader<'_>) -> Result<()> {
        self.clear(tick);
        let mut old = base.records().peekable();
        let mut last = 0u32;
        let mut first = true;
        loop {
            let what = u32::from(input.byte()?);
            if what == END {
                break;
            }
            let gap = input.varint()?;
            let id = last
                .checked_add(gap)
                .filter(|_| gap > 0 || first)
                .ok_or_else(broken)?;
            (last, first) = (id, false);
            while let Some(kept) = old.next_if(|old| old.id < id) {
                self.keep(&kept)?;
            }
            let known = old.next_if(|old| old.id == id);
            match (what, known) {
                (GONE, Some(_)) => {}
                (FRESH, _) => {
                    let kind = input.byte()?;
                    let count = input.varint()? as usize;
                    let bytes = input.take(count)?;
                    self.keep(&Record { id, kind, bytes })?;
                }
                (CHANGED, Some(known)) => {
                    self.keep(&known)?;
                    let start = self.bytes.len() - known.bytes.len();
                    for part in self.bytes[start..].chunks_mut(8) {
                        let mask = input.byte()?;
                        for (bit, byte) in part.iter_mut().enumerate() {
                            if mask >> bit & 1 != 0 {
                                *byte = input.byte()?;
                            }
                        }
                    }
                }
                _ => return Err(broken()),
            }
        }
        for kept in old {
            self.keep(&kept)?;
        }
        if input.is_empty() { Ok(()) } else { Err(broken()) }
    }

    fn keep(&mut self, record: &Record<'_>) -> Result<()> {
        let kept = self.put(record.id, record.kind, record.bytes);
        kept.then_some(()).ok_or_else(broken)
    }
}

fn write_whole(record: &Record<'_>, out: &mut Vec<u8>) {
    out.push(record.kind);
    put_varint(out, record.bytes.len() as u32);
    out.extend_from_slice(record.bytes);
}
