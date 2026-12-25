use crate::seat::Seat;
use crate::wire::{Reader, broken};
use crate::{Link, MOST_COMMAND_BYTES, PACKET_BYTES, kind};
use std::hash::{BuildHasher, RandomState};
use thrust_core::{Error, Result};

pub const MOST_SEATS: usize = 8;
const MOST_FORESEEN: u32 = 24;
const MOST_DELAY: u32 = 16;
const PROOF_EVERY: u32 = 30;
const PROOFS: usize = 8;
const ASK_AGAIN: f64 = 0.1;
const MOST_PACKETS: usize = 4096;
const MOST_STEPS: u32 = 8;

#[derive(Clone, Copy, Debug)]
pub struct PeersDesc {
    pub protocol: u32,
    pub rate: f32,
    pub delay: u32,
    pub foreseen: u32,
    pub patience: f32,
}

impl Default for PeersDesc {
    fn default() -> Self {
        Self {
            protocol: 0,
            rate: 60.0,
            delay: 2,
            foreseen: 8,
            patience: 10.0,
        }
    }
}

pub trait Rewind {
    type State: Default;

    fn command(&mut self, command: &mut Vec<u8>);
    fn save(&self, state: &mut Self::State);
    fn load(&mut self, state: &Self::State);
    fn proof(state: &Self::State) -> u64;
    fn step(&mut self, turn: &Turn<'_>);
}

pub struct Turn<'a> {
    pub tick: u32,
    pub again: bool,
    commands: [&'a [u8]; MOST_SEATS],
    seats: usize,
}

impl<'a> Turn<'a> {
    pub fn commands(&self) -> &[&'a [u8]] {
        &self.commands[..self.seats]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PeersState {
    Meeting,
    Playing,
    Split { tick: u32 },
    Left { seat: usize },
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PeersStats {
    pub trip: f32,
    pub rewinds: u32,
    pub replayed: u32,
    pub longest: u32,
    pub stalled: f32,
    pub proofs: u32,
    pub sent_bytes: u64,
}

pub struct Peers<L: Link, S> {
    link: L,
    desc: PeersDesc,
    own: usize,
    salt: u64,
    state: PeersState,
    seats: Vec<Seat<L::Address>>,
    states: Vec<S>,
    proofs: [(u32, u64); PROOFS],
    tick: u32,
    clock: f64,
    ahead: f32,
    last: Option<f64>,
    sent: f64,
    wrong: Option<u32>,
    packet: Vec<u8>,
    stats: PeersStats,
}

fn stamp(now: f64) -> u16 {
    (now * 1000.0) as u64 as u16
}

impl<L: Link, S: Default> Peers<L, S> {
    pub fn new(link: L, seats: &[Option<L::Address>], desc: PeersDesc) -> Result<Self> {
        let wrong = |text: &str| Err(Error::new("net.peers", text.to_owned()));
        let Some(own) = seats.iter().position(Option::is_none) else {
            return wrong("one seat without an address is the own one");
        };
        if seats.len() > MOST_SEATS || seats.iter().filter(|seat| seat.is_none()).count() != 1 {
            return wrong("up to 8 seats, and only the own one has no address");
        }
        if desc.foreseen > MOST_FORESEEN || desc.delay > MOST_DELAY {
            return wrong("up to 24 foreseen ticks and 16 of delay");
        }
        if !(1.0..=1000.0).contains(&desc.rate) {
            return wrong("the rate is not between 1 and 1000");
        }
        let mut seats: Vec<_> = seats.iter().map(|address| Seat::new(*address)).collect();
        for _ in 0..desc.delay {
            seats[own].next();
        }
        Ok(Self {
            link,
            desc,
            own,
            salt: RandomState::new().hash_one(own),
            state: PeersState::Meeting,
            seats,
            states: (0..desc.foreseen + 2).map(|_| S::default()).collect(),
            proofs: [(0, 0); PROOFS],
            tick: 0,
            clock: 0.0,
            ahead: 0.0,
            last: None,
            sent: f64::NEG_INFINITY,
            wrong: None,
            packet: Vec::with_capacity(PACKET_BYTES),
            stats: PeersStats::default(),
        })
    }

    pub fn state(&self) -> PeersState {
        self.state
    }

    pub fn tick(&self) -> u32 {
        self.tick
    }

    pub fn sure_tick(&self) -> u32 {
        self.known().min(self.tick)
    }

    fn known(&self) -> u32 {
        self.seats.iter().map(|seat| seat.known).min().unwrap_or(0)
    }

    pub fn link(&mut self) -> &mut L {
        &mut self.link
    }

    pub fn stats(&self) -> PeersStats {
        let trips = self.seats.iter().map(|seat| seat.trip);
        PeersStats {
            trip: trips.fold(0.0, f32::max),
            ..self.stats
        }
    }

    pub fn leave(&mut self) -> Result<()> {
        for seat in 0..self.seats.len() {
            let (Some(address), Some(salt)) = (self.seats[seat].address, self.seats[seat].salt) else {
                continue;
            };
            self.packet.clear();
            self.packet.push(kind::BYE);
            self.packet.extend(salt.to_le_bytes());
            for _ in 0..3 {
                self.link.send(address, &self.packet)?;
            }
        }
        self.state = PeersState::Left { seat: self.own };
        Ok(())
    }

    pub fn update(&mut self, now: f64, game: &mut impl Rewind<State = S>) -> Result<u32> {
        self.link.pass_time(now);
        let mut bytes = [0; PACKET_BYTES];
        for _ in 0..MOST_PACKETS {
            let Some((from, count)) = self.link.receive(&mut bytes)? else {
                break;
            };
            let seat = self.seats.iter().position(|seat| seat.address == Some(from));
            if let Some(seat) = seat {
                let _ = self.hear(now, seat, Reader::new(&bytes[..count]));
            }
        }
        let passed = (now - self.last.unwrap_or(now)).clamp(0.0, 0.25);
        self.last = Some(now);
        let steps = match self.state {
            PeersState::Meeting => {
                self.meet(now)?;
                0
            }
            PeersState::Playing => self.play(now, passed, game)?,
            PeersState::Split { .. } => {
                self.report(now)?;
                0
            }
            PeersState::Left { .. } => 0,
        };
        self.link.pass_time(now);
        Ok(steps)
    }

    fn meet(&mut self, now: f64) -> Result<()> {
        if self.seats.iter().all(|seat| seat.met || seat.address.is_none()) {
            self.state = PeersState::Playing;
            self.seats.iter_mut().for_each(|seat| seat.heard = now);
        }
        if now - self.sent >= ASK_AGAIN {
            self.sent = now;
            for seat in 0..self.seats.len() {
                self.greet(seat)?;
            }
        }
        Ok(())
    }

    fn greet(&mut self, seat: usize) -> Result<()> {
        let Some(address) = self.seats[seat].address else {
            return Ok(());
        };
        self.packet.clear();
        self.packet.push(kind::HELLO);
        self.packet.extend(self.desc.protocol.to_le_bytes());
        self.packet.extend(self.desc.rate.to_le_bytes());
        self.packet.push(self.seats.len() as u8);
        self.packet.push(self.own as u8);
        self.packet.push(u8::from(self.seats[seat].met));
        self.packet.extend(self.salt.to_le_bytes());
        let other = self.seats[seat].salt.unwrap_or(0);
        self.packet.extend(other.to_le_bytes());
        self.link.send(address, &self.packet)
    }

    fn hear(&mut self, now: f64, from: usize, mut packet: Reader<'_>) -> Result<()> {
        match packet.byte()? {
            kind::HELLO => {
                let same = packet.u32()? == self.desc.protocol
                    && packet.u32()? == self.desc.rate.to_bits()
                    && usize::from(packet.byte()?) == self.seats.len()
                    && usize::from(packet.byte()?) == from;
                let done = packet.byte()? != 0;
                let (salt, echo) = (packet.u64()?, packet.u64()?);
                let seat = &mut self.seats[from];
                if !same || seat.met && seat.salt != Some(salt) {
                    return Ok(());
                }
                seat.salt = Some(salt);
                seat.met |= echo == self.salt;
                if self.state == PeersState::Playing && !done {
                    self.greet(from)?;
                }
            }
            kind::BYE if packet.u64()? == self.salt && self.state == PeersState::Playing => {
                self.state = PeersState::Left { seat: from };
            }
            kind::DATA if packet.u64()? == self.salt => self.collect(now, from, packet)?,
            _ => {}
        }
        Ok(())
    }

    fn collect(&mut self, now: f64, from: usize, mut packet: Reader<'_>) -> Result<()> {
        let (tick, confirmed) = (packet.u32()?, packet.u32()?);
        let lead = f32::from(packet.u16()? as i16) / 16.0;
        let (sent, echo) = (packet.u16()?, packet.u16()?);
        let proof = (packet.u32()?, packet.u64()?);
        if confirmed > self.seats[self.own].known {
            return Err(broken());
        }
        let limit = self.tick + 2 * (MOST_FORESEEN + MOST_DELAY);
        let seat = &mut self.seats[from];
        let wrong = seat.read(&mut packet, self.tick, limit)?;
        self.wrong = [self.wrong, wrong].into_iter().flatten().min();
        seat.met |= seat.salt.is_some();
        seat.heard = now;
        seat.confirmed = seat.confirmed.max(confirmed);
        if tick >= seat.tick {
            (seat.tick, seat.lead, seat.stamp) = (tick, lead, sent);
            if echo != 0 {
                let trip = f32::from(stamp(now).wrapping_sub(echo)) / 1000.0;
                seat.trip += (trip - seat.trip) * if seat.trip == 0.0 { 1.0 } else { 0.1 };
            }
        }
        if proof.0 > seat.proof.0 {
            seat.proof = proof;
            self.compare();
        }
        Ok(())
    }

    fn compare(&mut self) {
        for seat in &self.seats {
            let (tick, proof) = seat.proof;
            let own = self.proofs.iter().find(|own| own.0 == tick && tick != 0);
            if own.is_some_and(|own| own.1 != proof) {
                self.state = PeersState::Split { tick };
            }
        }
    }

    fn step(&mut self, game: &mut impl Rewind<State = S>, tick: u32, again: bool) {
        for seat in &mut self.seats {
            seat.guess(tick);
        }
        let mut commands: [&[u8]; MOST_SEATS] = [&[]; MOST_SEATS];
        for (command, seat) in commands.iter_mut().zip(&self.seats) {
            *command = seat.used(tick);
        }
        let known = self.known();
        game.step(&Turn {
            tick,
            again,
            commands,
            seats: self.seats.len(),
        });
        if tick >= known && self.desc.foreseen > 0 || tick.is_multiple_of(PROOF_EVERY) {
            let slot = tick as usize % self.states.len();
            game.save(&mut self.states[slot]);
        }
    }

    fn prove<G: Rewind<State = S>>(&mut self) {
        let tick = self.stats.proofs * PROOF_EVERY + PROOF_EVERY;
        if self.sure_tick() < tick {
            return;
        }
        let proof = G::proof(&self.states[tick as usize % self.states.len()]);
        self.proofs[self.stats.proofs as usize % PROOFS] = (tick, proof);
        self.stats.proofs += 1;
        self.compare();
    }

    fn correct(&mut self, game: &mut impl Rewind<State = S>) {
        let Some(wrong) = self.wrong.take() else {
            return;
        };
        let slot = (wrong - 1) as usize % self.states.len();
        game.load(&self.states[slot]);
        for tick in wrong..=self.tick {
            self.step(game, tick, true);
        }
        let count = self.tick + 1 - wrong;
        self.stats.rewinds += 1;
        self.stats.replayed += count;
        self.stats.longest = self.stats.longest.max(count);
    }

    fn lead(&self, seat: &Seat<L::Address>) -> f32 {
        self.tick as f32 + self.clock as f32 - seat.tick as f32
    }

    fn play<G: Rewind<State = S>>(&mut self, now: f64, passed: f64, game: &mut G) -> Result<u32> {
        let patience = f64::from(self.desc.patience);
        let silent = |seat: &Seat<_>| seat.address.is_some() && now - seat.heard > patience;
        if let Some(seat) = self.seats.iter().position(silent) {
            self.state = PeersState::Left { seat };
            return Ok(0);
        }
        if self.tick == 0 {
            game.save(&mut self.states[0]);
        }
        self.correct(game);
        self.prove::<G>();
        let others = self.seats.iter().filter(|seat| seat.address.is_some());
        let ahead = others
            .map(|seat| (self.lead(seat) - seat.lead) * 0.5)
            .fold(f32::NEG_INFINITY, f32::max);
        self.ahead += (ahead - self.ahead) * (passed as f32 * 4.0).min(1.0);
        let speed = 1.0 - f64::from((self.ahead * 0.05).clamp(0.0, 0.1));
        self.clock += passed * f64::from(self.desc.rate) * speed;
        let mut steps = 0;
        while self.clock >= 1.0 && self.state == PeersState::Playing {
            let known = self.known();
            let blocked = self.tick + 1 > known + self.desc.foreseen;
            if blocked || steps == MOST_STEPS {
                self.stats.stalled += if blocked { passed as f32 } else { 0.0 };
                self.clock = 1.0;
                break;
            }
            self.clock -= 1.0;
            let command = self.seats[self.own].next();
            game.command(command);
            command.truncate(MOST_COMMAND_BYTES);
            self.tick += 1;
            self.step(game, self.tick, false);
            self.prove::<G>();
            steps += 1;
        }
        if steps > 0 {
            self.sent = f64::NEG_INFINITY;
        }
        self.report(now)?;
        Ok(steps)
    }

    fn report(&mut self, now: f64) -> Result<()> {
        if now - self.sent < 1.0 / f64::from(self.desc.rate) {
            return Ok(());
        }
        self.sent = now;
        let newest = self.proofs.iter().max_by_key(|proof| proof.0);
        let (tick, proof) = newest.copied().unwrap_or_default();
        for seat in &self.seats {
            let (Some(address), Some(salt)) = (seat.address, seat.salt) else {
                continue;
            };
            let lead = (self.lead(seat) * 16.0) as i16;
            let packet = &mut self.packet;
            packet.clear();
            packet.push(kind::DATA);
            packet.extend(salt.to_le_bytes());
            packet.extend(self.tick.to_le_bytes());
            packet.extend(seat.known.to_le_bytes());
            packet.extend((lead as u16).to_le_bytes());
            packet.extend(stamp(now).to_le_bytes());
            packet.extend(seat.stamp.to_le_bytes());
            packet.extend(tick.to_le_bytes());
            packet.extend(proof.to_le_bytes());
            self.seats[self.own].list(seat.confirmed, packet);
            self.stats.sent_bytes += packet.len() as u64;
            self.link.send(address, packet)?;
        }
        Ok(())
    }
}
