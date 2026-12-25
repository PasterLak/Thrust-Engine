use crate::wire::{Reader, broken, put_varint};
use crate::{MOST_LETTER_BYTES, MOST_MURMUR_BYTES, PACKET_BYTES, kind};
use std::collections::VecDeque;
use thrust_core::{Error, Result};

const FLIGHTS: usize = 256;
const LETTERS: usize = 256;
const PER_PACKET: usize = 8;
const PIECE: usize = 512;
const FIRST_GUESS: f32 = 0.2;
const SHORTEST_WAIT: f32 = 0.05;

#[derive(Clone, Copy, Default)]
struct Flight {
    number: u16,
    open: bool,
    time: f64,
    letters: [u16; PER_PACKET],
    count: u8,
}

struct Letter {
    id: u16,
    more: bool,
    bytes: Vec<u8>,
    sent: Option<f64>,
    arrived: bool,
}

pub(crate) struct Line {
    pub session: u64,
    pub heard: f64,
    pub trip: f32,
    pub loss: f32,
    next: u16,
    newest: Option<u16>,
    before: u32,
    flights: Box<[Flight; FLIGHTS]>,
    letters: VecDeque<Letter>,
    next_letter: u16,
    wanted: u16,
    early: Vec<Option<(bool, Vec<u8>)>>,
    parts: Vec<u8>,
    ready: VecDeque<Vec<u8>>,
}

fn ahead(a: u16, b: u16) -> i16 {
    a.wrapping_sub(b) as i16
}

impl Line {
    pub fn new(session: u64, now: f64) -> Self {
        Self {
            session,
            heard: now,
            trip: FIRST_GUESS,
            loss: 0.0,
            next: 0,
            newest: None,
            before: 0,
            flights: Box::new([Flight::default(); FLIGHTS]),
            letters: VecDeque::new(),
            next_letter: 0,
            wanted: 0,
            early: (0..LETTERS).map(|_| None).collect(),
            parts: Vec::new(),
            ready: VecDeque::new(),
        }
    }

    pub fn write_letter(&mut self, bytes: &[u8]) -> Result<()> {
        let pieces = bytes.len().div_ceil(PIECE).max(1);
        if bytes.len() > MOST_LETTER_BYTES || self.letters.len() + pieces > LETTERS {
            return Err(Error::new("net.letters", "too many bytes wait to be sent"));
        }
        for piece in 0..pieces {
            let start = piece * PIECE;
            let part = &bytes[start..(start + PIECE).min(bytes.len())];
            self.letters.push_back(Letter {
                id: self.next_letter,
                more: piece + 1 < pieces,
                bytes: part.to_vec(),
                sent: None,
                arrived: false,
            });
            self.next_letter = self.next_letter.wrapping_add(1);
        }
        Ok(())
    }

    pub fn murmur(&self, bytes: &[u8], out: &mut Vec<u8>) -> Result<()> {
        if bytes.len() > MOST_MURMUR_BYTES {
            return Err(Error::new("net.murmur", "a murmur must fit into one packet"));
        }
        out.clear();
        out.push(kind::MURMUR);
        out.extend(self.session.to_le_bytes());
        out.extend(bytes);
        Ok(())
    }

    pub fn next_letter(&mut self) -> Option<Vec<u8>> {
        self.ready.pop_front()
    }

    pub fn has_letters(&self) -> bool {
        !self.letters.is_empty()
    }

    pub fn start(&mut self, now: f64, body: usize, out: &mut Vec<u8>) {
        let number = self.next;
        self.next = self.next.wrapping_add(1);
        out.clear();
        out.push(kind::DATA);
        out.extend(self.session.to_le_bytes());
        out.extend(number.to_le_bytes());
        out.push(u8::from(self.newest.is_some()));
        out.extend(self.newest.unwrap_or(0).to_le_bytes());
        out.extend(self.before.to_le_bytes());
        let place = out.len();
        out.push(0);
        let mut flight = Flight {
            number,
            open: true,
            time: now,
            ..Flight::default()
        };
        let wait = f64::from((self.trip * 1.3).max(SHORTEST_WAIT));
        for letter in &mut self.letters {
            let count = usize::from(flight.count);
            let room = out.len() + letter.bytes.len() + 6 + body <= PACKET_BYTES;
            if count == PER_PACKET || !room {
                break;
            }
            if letter.arrived || letter.sent.is_some_and(|sent| now - sent < wait) {
                continue;
            }
            letter.sent = Some(now);
            out.extend(letter.id.to_le_bytes());
            out.push(u8::from(letter.more));
            put_varint(out, letter.bytes.len() as u32);
            out.extend(&letter.bytes);
            flight.letters[count] = letter.id;
            flight.count += 1;
        }
        out[place] = flight.count;
        let slot = &mut self.flights[usize::from(number) % FLIGHTS];
        if slot.open {
            self.loss += (1.0 - self.loss) * 0.02;
        }
        *slot = flight;
    }

    fn arrived(&mut self, number: u16, now: f64) {
        let flight = &mut self.flights[usize::from(number) % FLIGHTS];
        if !flight.open || flight.number != number {
            return;
        }
        flight.open = false;
        let trip = (now - flight.time) as f32;
        self.trip += (trip - self.trip) * 0.1;
        self.loss -= self.loss * 0.02;
        for id in &flight.letters[..usize::from(flight.count)] {
            if let Some(letter) = self.letters.iter_mut().find(|letter| letter.id == *id) {
                letter.arrived = true;
            }
        }
        while self.letters.front().is_some_and(|letter| letter.arrived) {
            self.letters.pop_front();
        }
    }

    fn is_fresh(&mut self, number: u16) -> bool {
        let Some(newest) = self.newest else {
            self.newest = Some(number);
            return true;
        };
        let step = ahead(number, newest);
        if step > 0 {
            let step = step as u32;
            self.before = if step > 32 {
                0
            } else {
                (self.before.unbounded_shl(step)) | 1 << (step - 1)
            };
            self.newest = Some(number);
            return true;
        }
        let back = i32::from(step).unsigned_abs();
        if back == 0 || back > 32 {
            return false;
        }
        let bit = 1 << (back - 1);
        let fresh = self.before & bit == 0;
        self.before |= bit;
        fresh
    }

    pub fn accept<'a>(&mut self, now: f64, mut packet: Reader<'a>) -> Result<Option<Reader<'a>>> {
        let number = packet.u16()?;
        let acks = packet.byte()? != 0;
        let (newest, before) = (packet.u16()?, packet.u32()?);
        if !self.is_fresh(number) {
            return Ok(None);
        }
        self.heard = now;
        if acks {
            self.arrived(newest, now);
            for back in 0..32 {
                if before >> back & 1 != 0 {
                    self.arrived(newest.wrapping_sub(back + 1), now);
                }
            }
        }
        for _ in 0..packet.byte()? {
            let (id, more) = (packet.u16()?, packet.byte()? != 0);
            let count = packet.varint()? as usize;
            if count > PIECE {
                return Err(broken());
            }
            let bytes = packet.take(count)?;
            let step = ahead(id, self.wanted);
            if (0..LETTERS as i16).contains(&step) {
                let slot = &mut self.early[usize::from(id) % LETTERS];
                slot.get_or_insert_with(|| (more, bytes.to_vec()));
            }
        }
        while self.ready.len() < LETTERS
            && let Some((more, bytes)) = self.early[usize::from(self.wanted) % LETTERS].take()
        {
            self.wanted = self.wanted.wrapping_add(1);
            if self.parts.len() + bytes.len() > MOST_LETTER_BYTES {
                return Err(broken());
            }
            self.parts.extend(bytes);
            if !more {
                self.ready.push_back(std::mem::take(&mut self.parts));
            }
        }
        Ok(Some(packet))
    }
}
