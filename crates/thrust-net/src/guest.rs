use crate::host::{HELLO_BYTES, KEPT_SHOTS, MOST_PIECES, PIECE, say};
use crate::line::Line;
use crate::wire::{Reader, broken};
use crate::{Link, MOST_COMMAND_BYTES, PACKET_BYTES, Shot, kind};
use std::hash::{BuildHasher, RandomState};
use thrust_core::Result;

const KEPT_COMMANDS: usize = 256;
const REPEATED: u32 = 12;
const ASK_AGAIN: f64 = 0.2;
const MOST_PACKETS: usize = 4096;
const MOST_STEPS: u32 = 8;
const EARLY: f32 = 2.0;
const LOST_CLOCK: f32 = 20.0;

#[derive(Clone, Copy, Debug)]
pub struct GuestDesc {
    pub protocol: u32,
    pub patience: f32,
}

impl Default for GuestDesc {
    fn default() -> Self {
        Self {
            protocol: 0,
            patience: 10.0,
        }
    }
}

pub trait Forecast {
    fn command(&mut self, tick: u32, command: &mut Vec<u8>);
    fn restore(&mut self, player: u8, shot: &Shot);
    fn step(&mut self, tick: u32, command: &[u8]);
    fn letter(&mut self, _bytes: &[u8]) {}
    fn murmur(&mut self, _bytes: &[u8]) {}
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GuestState {
    Asking,
    Joining,
    Playing,
    Refused,
    OtherVersion(u32),
    Closed,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct GuestStats {
    pub trip: f32,
    pub loss: f32,
    pub shots: u32,
    pub replayed: u32,
    pub clock_resets: u32,
    pub sent_bytes: u64,
}

#[derive(Default)]
struct Pieces {
    tick: u32,
    base: u32,
    count: u8,
    have: u32,
    sizes: [usize; MOST_PIECES],
    bytes: Vec<u8>,
}

pub struct Guest<L: Link> {
    link: L,
    host: L::Address,
    desc: GuestDesc,
    state: GuestState,
    salt: u64,
    mark: u64,
    asked: f64,
    since: Option<f64>,
    line: Line,
    player: u8,
    rate: f32,
    every: u32,
    tick: u32,
    clock: f64,
    last: f64,
    early: f32,
    commands: Vec<Vec<u8>>,
    first_command: u32,
    shots: Vec<Shot>,
    newest: u32,
    fresh: bool,
    slot: usize,
    pieces: Pieces,
    view: f64,
    packet: Vec<u8>,
    stats: GuestStats,
}

impl<L: Link> Guest<L> {
    pub fn new(link: L, host: L::Address, desc: GuestDesc) -> Self {
        Self {
            link,
            host,
            desc,
            state: GuestState::Asking,
            salt: RandomState::new().hash_one(host),
            mark: 0,
            asked: f64::NEG_INFINITY,
            since: None,
            line: Line::new(0, 0.0),
            player: 0,
            rate: 60.0,
            every: 1,
            tick: 0,
            clock: 0.0,
            last: 0.0,
            early: EARLY,
            commands: (0..KEPT_COMMANDS)
                .map(|_| Vec::with_capacity(MOST_COMMAND_BYTES))
                .collect(),
            first_command: 0,
            shots: vec![Shot::default(); KEPT_SHOTS],
            newest: 0,
            fresh: false,
            slot: 0,
            pieces: Pieces::default(),
            view: 0.0,
            packet: Vec::with_capacity(PACKET_BYTES),
            stats: GuestStats::default(),
        }
    }

    pub fn state(&self) -> GuestState {
        self.state
    }

    pub fn player(&self) -> Option<u8> {
        (self.state == GuestState::Playing).then_some(self.player)
    }

    pub fn tick(&self) -> u32 {
        self.tick
    }

    pub fn link(&mut self) -> &mut L {
        &mut self.link
    }

    pub fn stats(&self) -> GuestStats {
        GuestStats {
            trip: self.line.trip,
            loss: self.line.loss,
            ..self.stats
        }
    }

    pub fn write(&mut self, letter: &[u8]) -> Result<()> {
        self.line.write_letter(letter)
    }

    pub fn murmur(&mut self, bytes: &[u8]) -> Result<()> {
        if self.state != GuestState::Playing {
            return Ok(());
        }
        self.line.murmur(bytes, &mut self.packet)?;
        self.stats.sent_bytes += self.packet.len() as u64;
        self.link.send(self.host, &self.packet)
    }

    pub fn newest_shot(&self) -> Option<&Shot> {
        self.shot(self.newest)
    }

    fn shot(&self, tick: u32) -> Option<&Shot> {
        self.shots.iter().find(|shot| shot.tick == tick && tick != 0)
    }

    pub fn seen(&self) -> Option<(&Shot, &Shot, f32)> {
        let known = || self.shots.iter().filter(|shot| shot.tick != 0);
        let before = known()
            .filter(|shot| f64::from(shot.tick) <= self.view)
            .max_by_key(|shot| shot.tick);
        let after = known()
            .filter(|shot| f64::from(shot.tick) > self.view)
            .min_by_key(|shot| shot.tick);
        let before = before.or(after)?;
        let after = after.unwrap_or(before);
        let span = f64::from(after.tick.saturating_sub(before.tick)).max(1.0);
        let part = (self.view - f64::from(before.tick)) / span;
        Some((before, after, part.clamp(0.0, 1.0) as f32))
    }

    pub fn leave(&mut self) -> Result<()> {
        if self.state == GuestState::Playing {
            say(&mut self.packet, kind::BYE, &[self.mark]);
            for _ in 0..3 {
                self.link.send(self.host, &self.packet)?;
            }
        }
        self.state = GuestState::Closed;
        Ok(())
    }

    pub fn update(&mut self, now: f64, game: &mut impl Forecast) -> Result<u32> {
        self.link.pass_time(now);
        let mut bytes = [0; PACKET_BYTES];
        for _ in 0..MOST_PACKETS {
            let Some((from, count)) = self.link.receive(&mut bytes)? else {
                break;
            };
            if from == self.host {
                let _ = self.hear(now, Reader::new(&bytes[..count]), game);
            }
        }
        let steps = match self.state {
            GuestState::Asking | GuestState::Joining => {
                self.ask(now)?;
                0
            }
            GuestState::Playing => self.play(now, game)?,
            GuestState::Refused | GuestState::OtherVersion(_) | GuestState::Closed => 0,
        };
        self.last = now;
        self.link.pass_time(now);
        Ok(steps)
    }

    fn ask(&mut self, now: f64) -> Result<()> {
        let since = *self.since.get_or_insert(now);
        if now - since > f64::from(self.desc.patience) {
            self.state = GuestState::Closed;
        } else if now - self.asked >= ASK_AGAIN {
            self.asked = now;
            if self.state == GuestState::Asking {
                self.packet.clear();
                self.packet.push(kind::HELLO);
                self.packet.extend(self.desc.protocol.to_le_bytes());
                self.packet.extend(self.salt.to_le_bytes());
                self.packet.resize(HELLO_BYTES, 0);
            } else {
                say(&mut self.packet, kind::JOIN, &[self.salt, self.mark]);
            }
            self.link.send(self.host, &self.packet)?;
        }
        Ok(())
    }

    fn hear(&mut self, now: f64, mut packet: Reader<'_>, game: &mut impl Forecast) -> Result<()> {
        match (packet.byte()?, self.state) {
            (kind::CHALLENGE, GuestState::Asking) if packet.u64()? == self.salt => {
                self.mark = packet.u64()?;
                self.state = GuestState::Joining;
                self.asked = f64::NEG_INFINITY;
            }
            (kind::OTHER, GuestState::Asking) if packet.u64()? == self.salt => {
                self.state = GuestState::OtherVersion(packet.u32()?);
            }
            (kind::WELCOME, GuestState::Joining) if packet.u64()? == self.mark => {
                self.player = packet.byte()?;
                let rate = f32::from_bits(packet.u32()?);
                let every = packet.u32()?;
                if !(1.0..=1000.0).contains(&rate) || every == 0 {
                    return Err(broken());
                }
                (self.rate, self.every) = (rate, every);
                self.line.session = self.mark;
                self.line.heard = now;
                self.state = GuestState::Playing;
            }
            (kind::FULL, GuestState::Joining) if packet.u64()? == self.mark => {
                self.state = GuestState::Refused;
            }
            (kind::BYE, GuestState::Playing) if packet.u64()? == self.mark => {
                self.state = GuestState::Closed;
            }
            (kind::MURMUR, GuestState::Playing) if packet.u64()? == self.mark => {
                game.murmur(packet.rest());
            }
            (kind::DATA, GuestState::Playing) if packet.u64()? == self.mark => {
                if let Some(body) = self.line.accept(now, packet)?.filter(|body| !body.is_empty()) {
                    self.collect(body)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn collect(&mut self, mut body: Reader<'_>) -> Result<()> {
        let (tick, base) = (body.u32()?, body.u32()?);
        let margin = body.byte()? as i8;
        let (piece, count) = (body.byte()?, body.byte()?);
        let bytes = body.rest();
        let place = usize::from(piece);
        if piece >= count || usize::from(count) > MOST_PIECES || bytes.len() > PIECE {
            return Err(broken());
        }
        if margin != i8::MAX && piece == 0 && tick > self.newest {
            self.early = (self.early + 0.05).min(f32::from(margin));
        }
        if tick <= self.newest || tick < self.pieces.tick {
            return Ok(());
        }
        if tick > self.pieces.tick {
            self.pieces.tick = tick;
            (self.pieces.base, self.pieces.count, self.pieces.have) = (base, count, 0);
            self.pieces.bytes.resize(MOST_PIECES * PIECE, 0);
        }
        if count != self.pieces.count || base != self.pieces.base {
            return Err(broken());
        }
        if piece + 1 < count && bytes.len() != PIECE {
            return Err(broken());
        }
        self.pieces.bytes[place * PIECE..][..bytes.len()].copy_from_slice(bytes);
        self.pieces.sizes[place] = bytes.len();
        self.pieces.have |= 1 << piece;
        if self.pieces.have != (1 << count) - 1 {
            return Ok(());
        }
        let whole: usize = self.pieces.sizes[..usize::from(count)].iter().sum();
        let slot = (self.slot + 1) % KEPT_SHOTS;
        let mut shot = std::mem::take(&mut self.shots[slot]);
        let nothing = Shot::default();
        let base = if base == 0 {
            Some(&nothing)
        } else {
            self.shot(base)
        };
        let read = base.ok_or_else(broken).and_then(|base| {
            let input = Reader::new(&self.pieces.bytes[..whole]);
            shot.read_since(tick, base, input)
        });
        if read.is_err() {
            shot.clear(0);
        }
        self.shots[slot] = shot;
        read?;
        self.slot = slot;
        self.newest = tick;
        self.fresh = true;
        self.stats.shots += 1;
        Ok(())
    }

    fn play(&mut self, now: f64, game: &mut impl Forecast) -> Result<u32> {
        while let Some(letter) = self.line.next_letter() {
            game.letter(&letter);
        }
        if now - self.line.heard > f64::from(self.desc.patience) {
            self.state = GuestState::Closed;
            return Ok(0);
        }
        let passed = (now - self.last).clamp(0.0, 0.25) * f64::from(self.rate);
        if self.newest == 0 {
            if now - self.asked >= 0.05 {
                self.asked = now;
                self.line.start(now, 0, &mut self.packet);
                self.link.send(self.host, &self.packet)?;
            }
            return Ok(0);
        }
        self.correct(game);
        let error = EARLY - self.early;
        if error.abs() > LOST_CLOCK {
            self.set_clock();
        }
        let speed = 1.0 + (error * 0.02).clamp(-0.05, 0.1);
        self.clock += passed * f64::from(speed);
        let mut steps = 0;
        while self.clock >= 1.0 {
            self.clock -= 1.0;
            if steps == MOST_STEPS {
                self.clock = 0.0;
                break;
            }
            self.tick += 1;
            let command = &mut self.commands[self.tick as usize % KEPT_COMMANDS];
            command.clear();
            game.command(self.tick, command);
            command.truncate(MOST_COMMAND_BYTES);
            game.step(self.tick, command);
            steps += 1;
        }
        if steps > 0 {
            self.report(now)?;
        }
        let behind = f64::from(self.every) * 2.0 + 1.0;
        let wanted = f64::from(self.newest) - behind;
        self.view += passed;
        let off = wanted - self.view;
        if off.abs() > f64::from(self.rate) * 0.5 {
            self.view = wanted;
        } else {
            self.view += off * (passed * 0.05).min(1.0);
        }
        Ok(steps)
    }

    fn set_clock(&mut self) {
        let ahead = self.line.trip * self.rate + EARLY;
        self.tick = self.newest + ahead.ceil() as u32;
        self.first_command = self.tick + 1;
        (self.clock, self.early) = (0.0, EARLY);
        self.stats.clock_resets += 1;
    }

    fn correct(&mut self, game: &mut impl Forecast) {
        if !std::mem::take(&mut self.fresh) {
            return;
        }
        if self.tick < self.newest || self.tick - self.newest >= KEPT_COMMANDS as u32 {
            self.set_clock();
        }
        let Some(shot) = self.shots.iter().find(|shot| shot.tick == self.newest) else {
            return;
        };
        game.restore(self.player, shot);
        for tick in (self.newest + 1).max(self.first_command)..=self.tick {
            game.step(tick, &self.commands[tick as usize % KEPT_COMMANDS]);
            self.stats.replayed += 1;
        }
    }

    fn report(&mut self, now: f64) -> Result<()> {
        let count = (self.tick + 1).saturating_sub(self.first_command).min(REPEATED);
        let command = |back: u32| &self.commands[(self.tick - back) as usize % KEPT_COMMANDS];
        let mut size = 9;
        let mut fits = 0;
        while fits < count && size + command(fits).len() < PIECE {
            size += command(fits).len() + 1;
            fits += 1;
        }
        self.line.start(now, size, &mut self.packet);
        self.packet.extend(self.newest.to_le_bytes());
        self.packet.extend(self.tick.to_le_bytes());
        self.packet.push(fits as u8);
        for back in 0..fits {
            let command = &self.commands[(self.tick - back) as usize % KEPT_COMMANDS];
            self.packet.push(command.len() as u8);
            self.packet.extend_from_slice(command);
        }
        self.stats.sent_bytes += self.packet.len() as u64;
        self.link.send(self.host, &self.packet)
    }
}
