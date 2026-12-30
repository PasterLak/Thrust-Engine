use crate::line::Line;
use crate::wire::Reader;
use crate::{Link, MOST_COMMAND_BYTES, PACKET_BYTES, Shot, kind};
use std::hash::{BuildHasher, RandomState};
use thrust_core::{Error, Result};

pub(crate) const KEPT_SHOTS: usize = 32;
pub(crate) const PIECE: usize = 1100;
pub(crate) const MOST_PIECES: usize = 16;
const KEPT_COMMANDS: usize = 64;
const MOST_CATCH_UP: u32 = 8;
const MOST_PACKETS: usize = 4096;
const QUIET: i8 = i8::MAX;

#[derive(Clone, Copy, Debug)]
pub struct HostDesc {
    pub protocol: u32,
    pub rate: f32,
    pub every: u32,
    pub players: u8,
    pub patience: f32,
}

impl Default for HostDesc {
    fn default() -> Self {
        Self {
            protocol: 0,
            rate: 60.0,
            every: 3,
            players: 16,
            patience: 10.0,
        }
    }
}

pub trait Authority {
    fn join(&mut self, player: u8);
    fn leave(&mut self, player: u8);
    fn command(&mut self, player: u8, command: &[u8]);
    fn step(&mut self, tick: u32);
    fn show(&mut self, player: u8, shot: &mut Shot);
    fn letter(&mut self, _player: u8, _bytes: &[u8]) {}
    fn murmur(&mut self, _player: u8, _bytes: &[u8]) {}
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PlayerStats {
    pub trip: f32,
    pub loss: f32,
    pub missed: u32,
    pub sent_bytes: u64,
    pub oversized: u32,
}

#[derive(Default)]
struct Order {
    tick: u32,
    bytes: Vec<u8>,
}

struct Seat<A> {
    address: A,
    before: Option<u64>,
    line: Line,
    orders: Vec<Order>,
    last: Vec<u8>,
    commanded: bool,
    margin: i8,
    shots: Vec<Shot>,
    shot: usize,
    seen: u32,
    stats: PlayerStats,
}

pub struct Host<L: Link> {
    link: L,
    desc: HostDesc,
    secret: RandomState,
    seats: Vec<Option<Seat<L::Address>>>,
    tick: u32,
    next: Option<f64>,
    packet: Vec<u8>,
    delta: Vec<u8>,
    nothing: Shot,
}

impl<L: Link> Host<L> {
    pub fn new(link: L, desc: HostDesc) -> Result<Self> {
        if !(desc.rate >= 1.0 && desc.rate <= 1000.0 && desc.every > 0 && desc.players > 0) {
            return Err(Error::new(
                "net.host",
                "rate, every and players must be above zero",
            ));
        }
        Ok(Self {
            link,
            desc,
            secret: RandomState::new(),
            seats: (0..desc.players).map(|_| None).collect(),
            tick: 0,
            next: None,
            packet: Vec::with_capacity(PACKET_BYTES),
            delta: Vec::new(),
            nothing: Shot::default(),
        })
    }

    pub fn tick(&self) -> u32 {
        self.tick
    }

    pub fn link(&mut self) -> &mut L {
        &mut self.link
    }

    pub fn players(&self) -> impl Iterator<Item = u8> + '_ {
        let taken = |(seat, slot): (&Option<Seat<L::Address>>, u8)| seat.as_ref().map(|_| slot);
        self.seats.iter().zip(0..).filter_map(taken)
    }

    pub fn stats(&self, player: u8) -> Option<PlayerStats> {
        let seat = self.seats.get(usize::from(player))?.as_ref()?;
        Some(PlayerStats {
            trip: seat.line.trip,
            loss: seat.line.loss,
            ..seat.stats
        })
    }

    pub fn write(&mut self, player: u8, letter: &[u8]) -> Result<()> {
        let seat = self.seats.get_mut(usize::from(player)).and_then(Option::as_mut);
        let seat = seat.ok_or_else(|| Error::new("net.player", "no such player"))?;
        seat.line.write_letter(letter)
    }

    pub fn murmur(&mut self, player: u8, bytes: &[u8]) -> Result<()> {
        let Some(seat) = self.seats.get_mut(usize::from(player)).and_then(Option::as_mut) else {
            return Ok(());
        };
        seat.line.murmur(bytes, &mut self.packet)?;
        seat.stats.sent_bytes += self.packet.len() as u64;
        self.link.send(seat.address, &self.packet)
    }

    pub fn dismiss(&mut self, player: u8, game: &mut impl Authority) -> Result<()> {
        let Some(seat) = self.seats.get_mut(usize::from(player)).and_then(Option::take) else {
            return Ok(());
        };
        game.leave(player);
        say(&mut self.packet, kind::BYE, &[seat.line.session]);
        for _ in 0..3 {
            self.link.send(seat.address, &self.packet)?;
        }
        Ok(())
    }

    pub fn update(&mut self, now: f64, game: &mut impl Authority) -> Result<u32> {
        self.link.pass_time(now);
        let mut bytes = [0; PACKET_BYTES];
        for _ in 0..MOST_PACKETS {
            let Some((from, count)) = self.link.receive(&mut bytes)? else {
                break;
            };
            self.hear(now, from, &bytes[..count], game)?;
        }
        for player in 0..self.desc.players {
            let Some(seat) = &mut self.seats[usize::from(player)] else {
                continue;
            };
            let silent = now - seat.line.heard > f64::from(self.desc.patience);
            while let Some(letter) = seat.line.next_letter() {
                game.letter(player, &letter);
            }
            if silent {
                self.dismiss(player, game)?;
            }
        }
        let length = 1.0 / f64::from(self.desc.rate);
        let mut next = self.next.unwrap_or(now);
        let mut steps = 0;
        while next <= now {
            if steps == MOST_CATCH_UP {
                next = now + length;
                break;
            }
            self.step(now, game)?;
            next += length;
            steps += 1;
        }
        self.next = Some(next);
        self.link.pass_time(now);
        Ok(steps)
    }

    fn step(&mut self, now: f64, game: &mut impl Authority) -> Result<()> {
        self.tick += 1;
        let tick = self.tick;
        for (seat, player) in self.seats.iter_mut().zip(0..) {
            let Some(seat) = seat else {
                continue;
            };
            let order = &seat.orders[tick as usize % KEPT_COMMANDS];
            if order.tick == tick {
                seat.last.clear();
                seat.last.extend_from_slice(&order.bytes);
            } else if seat.commanded {
                seat.stats.missed += 1;
            }
            if seat.commanded {
                game.command(player, &seat.last);
            }
        }
        game.step(tick);
        if tick.is_multiple_of(self.desc.every) {
            for player in 0..self.desc.players {
                self.show(now, player, game)?;
            }
        }
        Ok(())
    }

    fn show(&mut self, now: f64, player: u8, game: &mut impl Authority) -> Result<()> {
        let Some(seat) = &mut self.seats[usize::from(player)] else {
            return Ok(());
        };
        let slot = (seat.shot + 1) % KEPT_SHOTS;
        let mut shot = std::mem::take(&mut seat.shots[slot]);
        shot.clear(self.tick);
        game.show(player, &mut shot);
        shot.seal();
        let base = seat
            .shots
            .iter()
            .find(|shot| shot.tick == seat.seen && seat.seen != 0);
        let base = base.unwrap_or(&self.nothing);
        self.delta.clear();
        shot.write_since(base, &mut self.delta);
        let base = base.tick;
        seat.shots[slot] = shot;
        seat.shot = slot;
        let pieces = self.delta.len().div_ceil(PIECE);
        if pieces > MOST_PIECES {
            seat.stats.oversized += 1;
            return Ok(());
        }
        if seat.line.has_letters() && self.delta.len() > PIECE / 2 {
            seat.line.start(now, 0, &mut self.packet);
            seat.stats.sent_bytes += self.packet.len() as u64;
            self.link.send(seat.address, &self.packet)?;
        }
        for (part, piece) in self.delta.chunks(PIECE).zip(0u8..) {
            let packet = &mut self.packet;
            seat.line.start(now, part.len() + 11, packet);
            packet.extend(self.tick.to_le_bytes());
            packet.extend(base.to_le_bytes());
            packet.push(seat.margin as u8);
            packet.extend([piece, pieces as u8]);
            packet.extend_from_slice(part);
            seat.stats.sent_bytes += packet.len() as u64;
            self.link.send(seat.address, packet)?;
        }
        seat.margin = QUIET;
        Ok(())
    }

    fn hear(&mut self, now: f64, from: L::Address, bytes: &[u8], game: &mut impl Authority) -> Result<()> {
        let mut packet = Reader::new(bytes);
        let Ok(what) = packet.byte() else {
            return Ok(());
        };
        match what {
            kind::HELLO if bytes.len() >= HELLO_BYTES => {
                let (Ok(protocol), Ok(salt)) = (packet.u32(), packet.u64()) else {
                    return Ok(());
                };
                if protocol == self.desc.protocol {
                    let mark = self.secret.hash_one((from, salt));
                    say(&mut self.packet, kind::CHALLENGE, &[salt, mark]);
                } else {
                    say(&mut self.packet, kind::OTHER, &[salt]);
                    self.packet.extend(self.desc.protocol.to_le_bytes());
                }
                self.link.send(from, &self.packet)
            }
            kind::JOIN => {
                let (Ok(salt), Ok(mark)) = (packet.u64(), packet.u64()) else {
                    return Ok(());
                };
                if mark == self.secret.hash_one((from, salt)) {
                    self.seat(now, from, mark, game)?;
                }
                Ok(())
            }
            kind::DATA | kind::BYE | kind::MURMUR => {
                let Ok(session) = packet.u64() else {
                    return Ok(());
                };
                let known = |seat: &Option<Seat<L::Address>>| {
                    seat.as_ref()
                        .is_some_and(|seat| seat.address == from && seat.line.session == session)
                };
                let Some(player) = self.seats.iter().position(known) else {
                    return Ok(());
                };
                if what == kind::BYE {
                    self.seats[player] = None;
                    game.leave(player as u8);
                } else if what == kind::MURMUR {
                    game.murmur(player as u8, packet.rest());
                } else if let Some(seat) = &mut self.seats[player] {
                    let _ = seat.obey(now, self.tick, packet);
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn seat(&mut self, now: f64, from: L::Address, mark: u64, game: &mut impl Authority) -> Result<()> {
        let own = |seat: &Option<Seat<L::Address>>| {
            seat.as_ref()
                .is_some_and(|seat| seat.address == from && seat.line.session == mark)
        };
        let mut place = self.seats.iter().position(own);
        if place.is_none() {
            let same =
                |seat: &Option<Seat<L::Address>>| seat.as_ref().is_some_and(|seat| seat.address == from);
            let old = self.seats.iter().position(same);
            let before = old.and_then(|old| self.seats[old].take());
            if before.as_ref().is_some_and(|seat| seat.before == Some(mark)) {
                self.seats[old.unwrap_or(0)] = before;
                return Ok(());
            }
            if let Some(old) = old {
                game.leave(old as u8);
            }
            place = old.or_else(|| self.seats.iter().position(Option::is_none));
            if let Some(free) = place {
                self.seats[free] = Some(Seat {
                    address: from,
                    before: before.map(|seat| seat.line.session),
                    line: Line::new(mark, now),
                    orders: (0..KEPT_COMMANDS).map(|_| Order::default()).collect(),
                    last: Vec::with_capacity(MOST_COMMAND_BYTES),
                    commanded: false,
                    margin: QUIET,
                    shots: vec![Shot::default(); KEPT_SHOTS],
                    shot: 0,
                    seen: 0,
                    stats: PlayerStats::default(),
                });
                game.join(free as u8);
            }
        }
        match place {
            Some(player) => {
                say(&mut self.packet, kind::WELCOME, &[mark]);
                self.packet.push(player as u8);
                self.packet.extend(self.desc.rate.to_le_bytes());
                self.packet.extend(self.desc.every.to_le_bytes());
            }
            None => say(&mut self.packet, kind::FULL, &[mark]),
        }
        self.link.send(from, &self.packet)
    }
}

impl<A> Seat<A> {
    fn obey(&mut self, now: f64, done: u32, packet: Reader<'_>) -> Result<()> {
        let Some(mut body) = self.line.accept(now, packet)? else {
            return Ok(());
        };
        if body.is_empty() {
            return Ok(());
        }
        let seen = body.u32()?;
        if seen > self.seen && self.shots.iter().any(|shot| shot.tick == seen) {
            self.seen = seen;
        }
        let newest = body.u32()?;
        let count = u32::from(body.byte()?);
        let early = i64::from(newest) - i64::from(done) - 1;
        if count > 0 {
            self.margin = self.margin.min(early.clamp(-100, 100) as i8);
        }
        for back in 0..count {
            let length = usize::from(body.byte()?);
            let bytes = body.take(length)?;
            let Some(tick) = newest.checked_sub(back) else {
                break;
            };
            if length > MOST_COMMAND_BYTES || tick <= done || tick - done > KEPT_COMMANDS as u32 {
                continue;
            }
            self.commanded = true;
            let order = &mut self.orders[tick as usize % KEPT_COMMANDS];
            if order.tick != tick {
                order.tick = tick;
                order.bytes.clear();
                order.bytes.extend_from_slice(bytes);
            }
        }
        Ok(())
    }
}

pub(crate) const HELLO_BYTES: usize = 512;

pub(crate) fn say(packet: &mut Vec<u8>, what: u8, words: &[u64]) {
    packet.clear();
    packet.push(what);
    for word in words {
        packet.extend(word.to_le_bytes());
    }
}
