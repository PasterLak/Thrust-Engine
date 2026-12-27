use crate::room::{
    ASK_BYTES, Listing, MOST_INFO_BYTES, Place, RELAY_HEAD, member, put_address, put_info, read_address,
    read_info, say, stand_in,
};
use crate::wire::{Reader, broken};
use crate::{Link, RoomCode};
use std::net::SocketAddr;
use thrust_core::{Error, Result};

const LARGEST: usize = 2048;
const ASK_AGAIN: f64 = 0.25;
const KEEP_EVERY: f64 = 1.0;
const POKE_FAST: f64 = 0.1;
const POKE_SLOW: f64 = 1.0;
const SEARCH: f64 = 5.0;
const SILENT: f64 = 4.0;
const PATIENCE: f64 = 10.0;
const HEARD: u8 = 1;
const SETTLED: u8 = 2;

#[derive(Clone, Copy, Debug)]
pub struct RoomDesc<'a> {
    pub seats: u8,
    pub listed: bool,
    pub mesh: bool,
    pub info: &'a [u8],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RoomState {
    Outside,
    Asking,
    Inside,
    Refused,
    Closed,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Way {
    Searching,
    Relayed,
    Direct(SocketAddr),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Friend {
    pub seat: u8,
    pub address: SocketAddr,
    pub way: Way,
}

enum Wish {
    Nothing,
    Open { seats: u8, flags: u8, info: Vec<u8> },
    Join(RoomCode),
}

struct Other {
    place: Place,
    begun: f64,
    poked: f64,
    from: Option<SocketAddr>,
    heard: f64,
    direct: bool,
}

pub struct Rendezvous<L: Link<Address = SocketAddr>> {
    link: L,
    broker: SocketAddr,
    protocol: u32,
    local: Option<SocketAddr>,
    now: f64,
    mark: Option<u64>,
    wish: Wish,
    state: RoomState,
    since: f64,
    asked: f64,
    answered: f64,
    code: Option<RoomCode>,
    token: u64,
    seats: u8,
    seat: u8,
    id: u32,
    public: Option<SocketAddr>,
    relays: bool,
    info: Vec<u8>,
    others: Vec<Other>,
    listing: Option<u16>,
    rooms: Vec<Listing>,
    packet: Vec<u8>,
    receiving: Box<[u8; LARGEST]>,
}

impl<L: Link<Address = SocketAddr>> Rendezvous<L> {
    pub fn new(link: L, broker: SocketAddr, protocol: u32, local: Option<SocketAddr>) -> Self {
        Self {
            link,
            broker,
            protocol,
            local,
            now: 0.0,
            mark: None,
            wish: Wish::Nothing,
            state: RoomState::Outside,
            since: 0.0,
            asked: f64::NEG_INFINITY,
            answered: 0.0,
            code: None,
            token: 0,
            seats: 0,
            seat: 0,
            id: 0,
            public: None,
            relays: false,
            info: Vec::new(),
            others: Vec::new(),
            listing: None,
            rooms: Vec::new(),
            packet: Vec::with_capacity(LARGEST),
            receiving: Box::new([0; LARGEST]),
        }
    }

    pub fn inner(&mut self) -> &mut L {
        &mut self.link
    }

    pub fn state(&self) -> RoomState {
        self.state
    }

    pub fn code(&self) -> Option<RoomCode> {
        self.code.filter(|_| self.state == RoomState::Inside)
    }

    pub fn seat(&self) -> Option<u8> {
        self.code().map(|_| self.seat)
    }

    pub fn seats(&self) -> u8 {
        self.seats
    }

    pub fn info(&self) -> &[u8] {
        &self.info
    }

    pub fn rooms(&self) -> &[Listing] {
        &self.rooms
    }

    pub fn friends(&self) -> impl Iterator<Item = Friend> + '_ {
        self.others.iter().map(|other| Friend {
            seat: other.place.seat,
            address: stand_in(other.place.id),
            way: match other.from {
                Some(from) if other.direct => Way::Direct(from),
                _ if self.relays => Way::Relayed,
                _ => Way::Searching,
            },
        })
    }

    pub fn open(&mut self, desc: &RoomDesc<'_>) -> Result<()> {
        if desc.info.len() > MOST_INFO_BYTES {
            return Err(Error::new("net.room", "too many bytes describe the room"));
        }
        if self.state == RoomState::Inside {
            self.leave()?;
        }
        self.begin(Wish::Open {
            seats: desc.seats,
            flags: u8::from(desc.listed) | u8::from(desc.mesh) << 1,
            info: desc.info.to_vec(),
        });
        Ok(())
    }

    pub fn join(&mut self, code: RoomCode) {
        self.begin(Wish::Join(code));
    }

    pub fn ask_rooms(&mut self) {
        self.rooms.clear();
        self.listing = Some(0);
        self.asked = f64::NEG_INFINITY;
    }

    pub fn leave(&mut self) -> Result<()> {
        if self.state == RoomState::Inside {
            for _ in 0..3 {
                self.start(say::LEAVE);
                let code = self.code.map(RoomCode::bits);
                self.packet.extend(code.into_iter().flat_map(u32::to_le_bytes));
                self.link.send(self.broker, &self.packet)?;
            }
        }
        self.close(RoomState::Outside);
        Ok(())
    }

    fn begin(&mut self, wish: Wish) {
        self.wish = wish;
        self.state = RoomState::Asking;
        self.others.clear();
        (self.since, self.asked) = (f64::INFINITY, f64::NEG_INFINITY);
    }

    fn close(&mut self, state: RoomState) {
        self.wish = Wish::Nothing;
        self.state = state;
        self.others.clear();
    }

    fn start(&mut self, kind: u8) {
        self.packet.clear();
        self.packet.push(kind);
        self.packet.extend(self.mark.unwrap_or(0).to_le_bytes());
    }

    fn ask(&mut self) -> Result<()> {
        let inside = self.state == RoomState::Inside;
        self.since = self.since.min(self.now);
        let waits = self.state == RoomState::Asking || self.listing.is_some();
        if waits && self.state == RoomState::Asking && self.now - self.since > PATIENCE {
            self.close(RoomState::Closed);
        }
        if inside && self.now - self.answered > PATIENCE {
            self.relays = false;
        }
        let every = if waits { ASK_AGAIN } else { KEEP_EVERY };
        if !(waits || inside) || self.now - self.asked < every {
            return Ok(());
        }
        self.asked = self.now;
        if self.mark.is_none() {
            self.packet.clear();
            self.packet.push(say::ASK);
            self.packet.resize(ASK_BYTES, 0);
            return self.link.send(self.broker, &self.packet);
        }
        if let Some(skipped) = self.listing {
            self.start(say::LIST);
            self.packet.extend(self.protocol.to_le_bytes());
            self.packet.extend(skipped.to_le_bytes());
            self.link.send(self.broker, &self.packet)?;
        }
        if inside {
            self.start(say::KEEP);
            return self.link.send(self.broker, &self.packet);
        }
        let wish = std::mem::replace(&mut self.wish, Wish::Nothing);
        match &wish {
            Wish::Nothing => {}
            Wish::Open { seats, flags, info } => {
                self.start(say::OPEN);
                self.packet.extend(self.protocol.to_le_bytes());
                self.packet.extend([*seats, *flags]);
                put_address(&mut self.packet, self.local);
                put_info(&mut self.packet, info);
                self.link.send(self.broker, &self.packet)?;
            }
            Wish::Join(code) => {
                self.start(say::JOIN);
                self.packet.extend(self.protocol.to_le_bytes());
                self.packet.extend(code.bits().to_le_bytes());
                put_address(&mut self.packet, self.local);
                self.link.send(self.broker, &self.packet)?;
            }
        }
        self.wish = wish;
        Ok(())
    }

    fn poke(&mut self, place: usize, to: SocketAddr) -> Result<()> {
        let other = &self.others[place];
        let flags = if other.from.is_some() { HEARD } else { 0 } | if other.direct { SETTLED } else { 0 };
        self.packet.clear();
        self.packet.push(say::POKE);
        self.packet.extend(self.token.to_le_bytes());
        self.packet.extend(self.id.to_le_bytes());
        self.packet.push(flags);
        self.link.send(to, &self.packet)
    }

    fn search(&mut self) -> Result<()> {
        for place in 0..self.others.len() {
            let now = self.now;
            let other = &mut self.others[place];
            if other.from.is_some() && now - other.heard > SILENT {
                (other.from, other.direct, other.begun) = (None, false, now);
            }
            let fast = !other.direct && now - other.begun < SEARCH;
            if now - other.poked < if fast { POKE_FAST } else { POKE_SLOW } {
                continue;
            }
            other.poked = now;
            let (direct, from, Place { public, local, .. }) = (other.direct, other.from, other.place);
            if let Some(from) = from {
                self.poke(place, from)?;
            }
            if direct {
                continue;
            }
            if from != Some(public) {
                self.poke(place, public)?;
            }
            let near = self.public.is_some_and(|own| own.ip() == public.ip());
            if let Some(local) = local.filter(|local| near && from != Some(*local) && *local != public) {
                self.poke(place, local)?;
            }
        }
        Ok(())
    }

    fn poked(&mut self, from: SocketAddr, count: usize) -> Result<()> {
        let mut packet = Reader::new(&self.receiving[1..count]);
        let (token, id, flags) = (packet.u64()?, packet.u32()?, packet.byte()?);
        let known = |other: &Other| other.place.id == id;
        let place = self.others.iter().position(known);
        let Some(place) = place.filter(|_| token == self.token) else {
            return Ok(());
        };
        let other = &mut self.others[place];
        if other.from.is_none() {
            other.from = Some(from);
        }
        if other.from == Some(from) {
            other.heard = self.now;
            other.direct |= flags & HEARD != 0;
        }
        if flags & SETTLED == 0 && other.direct {
            self.poke(place, from)?;
        }
        Ok(())
    }

    fn hear(&mut self, count: usize) -> Result<()> {
        let mut packet = Reader::new(&self.receiving[..count]);
        let (kind, mark) = (packet.byte()?, packet.u64()?);
        if kind != say::MARK && self.mark != Some(mark) {
            return Ok(());
        }
        match kind {
            say::MARK if self.mark.is_none() => {
                self.mark = Some(mark);
                self.asked = f64::NEG_INFINITY;
            }
            say::NO => {
                self.mark = None;
                match self.state {
                    RoomState::Asking => self.close(RoomState::Refused),
                    RoomState::Inside => (self.state, self.relays) = (RoomState::Closed, false),
                    _ => {}
                }
            }
            say::ROOMS => {
                let skipped = packet.u16()?;
                if self.listing != Some(skipped) {
                    return Ok(());
                }
                let before = self.rooms.len();
                while packet.byte()? != 0 {
                    self.rooms.push(Listing {
                        code: RoomCode::new(packet.u32()?.into()),
                        members: packet.byte()?,
                        seats: packet.byte()?,
                        info: read_info(&mut packet)?.to_vec(),
                    });
                }
                let more = self.rooms.len() > before && self.rooms.len() < usize::from(u16::MAX);
                self.listing = more.then_some(self.rooms.len() as u16);
                self.asked = f64::NEG_INFINITY;
            }
            say::ROOM if matches!(self.state, RoomState::Asking | RoomState::Inside) => {
                let code = RoomCode::new(packet.u32()?.into());
                let wanted = match (self.state, &self.wish) {
                    (RoomState::Inside, _) => self.code == Some(code),
                    (_, Wish::Join(wanted)) => *wanted == code,
                    _ => self.code != Some(code),
                };
                if !wanted {
                    return Ok(());
                }
                self.token = packet.u64()?;
                (self.seats, self.relays) = (packet.byte()?, packet.byte()? != 0);
                (self.seat, self.id) = (packet.byte()?, packet.u32()?);
                self.public = read_address(&mut packet)?;
                let info = read_info(&mut packet)?;
                self.info.clear();
                self.info.extend_from_slice(info);
                let mut kept = 0u32;
                while packet.byte()? != 0 {
                    let place = Place {
                        seat: packet.byte()?,
                        id: packet.u32()?,
                        public: read_address(&mut packet)?.ok_or_else(broken)?,
                        local: read_address(&mut packet)?,
                    };
                    let known = |other: &Other| other.place.id == place.id;
                    let slot = self.others.iter().position(known).unwrap_or_else(|| {
                        self.others.push(Other {
                            place,
                            begun: self.now,
                            poked: f64::NEG_INFINITY,
                            from: None,
                            heard: 0.0,
                            direct: false,
                        });
                        self.others.len() - 1
                    });
                    kept |= 1u32.checked_shl(slot as u32).ok_or_else(broken)?;
                }
                let mut slot = 0;
                self.others.retain(|_| {
                    slot += 1;
                    kept >> (slot - 1) & 1 != 0
                });
                self.code = Some(code);
                self.answered = self.now;
                if self.state == RoomState::Asking {
                    self.state = RoomState::Inside;
                    self.asked = self.now;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn relayed(&self, count: usize, into: &mut [u8]) -> Option<(SocketAddr, usize)> {
        let (_, rest) = self.receiving[..count].split_first()?;
        let (id, bytes) = rest.split_first_chunk::<4>()?;
        let id = u32::from_le_bytes(*id);
        self.others.iter().find(|other| other.place.id == id)?;
        into.get_mut(..bytes.len())?.copy_from_slice(bytes);
        Some((stand_in(id), bytes.len()))
    }
}

impl<L: Link<Address = SocketAddr>> Link for Rendezvous<L> {
    type Address = SocketAddr;

    fn pass_time(&mut self, now: f64) {
        self.now = now;
        self.link.pass_time(now);
        let _ = self.ask();
        let _ = self.search();
    }

    fn send(&mut self, to: SocketAddr, bytes: &[u8]) -> Result<()> {
        let Some(id) = member(to) else {
            return self.link.send(to, bytes);
        };
        let Some(other) = self.others.iter().find(|other| other.place.id == id) else {
            return Ok(());
        };
        if let Some(from) = other.from.filter(|_| other.direct) {
            return self.link.send(from, bytes);
        }
        if !self.relays {
            return Ok(());
        }
        self.packet.clear();
        self.packet.push(say::RELAY);
        self.packet.extend(id.to_le_bytes());
        debug_assert_eq!(self.packet.len(), RELAY_HEAD);
        self.packet.extend_from_slice(bytes);
        self.link.send(self.broker, &self.packet)
    }

    fn receive(&mut self, into: &mut [u8]) -> Result<Option<(SocketAddr, usize)>> {
        while let Some((from, count)) = self.link.receive(&mut self.receiving[..])? {
            let kind = self.receiving[..count].first().copied();
            if kind == Some(say::POKE) {
                let _ = self.poked(from, count);
                continue;
            }
            if from == self.broker {
                if kind != Some(say::RELAY) {
                    let _ = self.hear(count);
                } else if let Some(found) = self.relayed(count, into) {
                    return Ok(Some(found));
                }
                continue;
            }
            if member(from).is_some() {
                continue;
            }
            let friend = self.others.iter_mut().find(|other| other.from == Some(from));
            let shown = friend.map_or(from, |other| {
                other.heard = self.now;
                stand_in(other.place.id)
            });
            if let Some(target) = into.get_mut(..count) {
                target.copy_from_slice(&self.receiving[..count]);
                return Ok(Some((shown, count)));
            }
        }
        Ok(None)
    }
}
