use crate::link::network;
use crate::room::{ASK_BYTES, Place, RELAY_HEAD, put_address, put_info, read_address, read_info, say};
use crate::wire::Reader;
use crate::{Link, MOST_MEMBERS, PACKET_BYTES, RoomCode};
use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::net::SocketAddr;
use thrust_core::Result;

const MOST_PACKETS: usize = 4096;
const SILENT: f64 = 15.0;
const BURST: f64 = 0.5;
const LARGEST: usize = 2048;

#[derive(Clone, Copy, Debug)]
pub struct BrokerDesc {
    pub rooms: usize,
    pub rooms_per_address: usize,
    pub relayed_bytes_a_second: u32,
}

impl Default for BrokerDesc {
    fn default() -> Self {
        Self {
            rooms: 1024,
            rooms_per_address: 16,
            relayed_bytes_a_second: 256 << 10,
        }
    }
}

struct Member {
    place: Place,
    heard: f64,
    allowance: f64,
    refilled: f64,
}

struct Room {
    protocol: u32,
    token: u64,
    seats: u8,
    listed: bool,
    mesh: bool,
    info: Vec<u8>,
    members: Vec<Member>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BrokerStats {
    pub rooms: usize,
    pub members: usize,
    pub relayed_bytes: u64,
}

pub struct Broker<L: Link<Address = SocketAddr>> {
    link: L,
    desc: BrokerDesc,
    secret: RandomState,
    drawn: u64,
    rooms: HashMap<RoomCode, Room>,
    inside: HashMap<SocketAddr, RoomCode>,
    swept: f64,
    relayed: u64,
    packet: Vec<u8>,
}

impl<L: Link<Address = SocketAddr>> Broker<L> {
    pub fn new(link: L, desc: BrokerDesc) -> Self {
        Self {
            link,
            desc,
            secret: RandomState::new(),
            drawn: 0,
            rooms: HashMap::new(),
            inside: HashMap::new(),
            swept: 0.0,
            relayed: 0,
            packet: Vec::with_capacity(PACKET_BYTES),
        }
    }

    pub fn stats(&self) -> BrokerStats {
        BrokerStats {
            rooms: self.rooms.len(),
            members: self.inside.len(),
            relayed_bytes: self.relayed,
        }
    }

    pub fn update(&mut self, now: f64) -> Result<()> {
        self.link.pass_time(now);
        let mut bytes = [0; LARGEST];
        for _ in 0..MOST_PACKETS {
            let Some((from, count)) = self.link.receive(&mut bytes)? else {
                break;
            };
            let _ = self.hear(now, from, &bytes[..count]);
        }
        if now - self.swept >= 1.0 {
            self.swept = now;
            let inside = &mut self.inside;
            self.rooms.retain(|_, room| {
                let opened = room.members.first().map(|member| member.place.id);
                room.members.retain(|member| {
                    let here = now - member.heard < SILENT;
                    if !here {
                        inside.remove(&member.place.public);
                    }
                    here
                });
                let lives = opened.is_some() && opened == room.members.first().map(|member| member.place.id);
                if !lives {
                    for member in &room.members {
                        inside.remove(&member.place.public);
                    }
                }
                lives
            });
        }
        self.link.pass_time(now);
        Ok(())
    }

    fn draw(&mut self) -> u64 {
        self.drawn += 1;
        self.secret.hash_one((self.drawn, "draw"))
    }

    fn hear(&mut self, now: f64, from: SocketAddr, bytes: &[u8]) -> Result<()> {
        let mut packet = Reader::new(bytes);
        let kind = packet.byte()?;
        if kind == say::RELAY {
            return self.relay(now, from, bytes);
        }
        let mark = self.mark(from);
        if kind == say::ASK {
            if bytes.len() < ASK_BYTES {
                return Ok(());
            }
            self.packet.clear();
            self.packet.push(say::MARK);
            self.packet.extend(mark.to_le_bytes());
            return self.link.send(from, &self.packet);
        }
        let shown = packet.u64()?;
        if shown != mark {
            return self.refuse(from, shown);
        }
        match kind {
            say::OPEN => self.open(now, from, packet),
            say::JOIN => self.join(now, from, packet),
            say::KEEP => self.keep(now, from),
            say::LEAVE => {
                let left = packet.u32().ok().map(|code| RoomCode::new(code.into()));
                if left.is_some_and(|left| self.inside.get(&from) != Some(&left)) {
                    return Ok(());
                }
                self.leave(from)
            }
            say::LIST => self.list(from, packet),
            _ => Ok(()),
        }
    }

    fn mark(&self, of: SocketAddr) -> u64 {
        self.secret.hash_one((of, "mark"))
    }

    fn refuse(&mut self, to: SocketAddr, mark: u64) -> Result<()> {
        self.packet.clear();
        self.packet.push(say::NO);
        self.packet.extend(mark.to_le_bytes());
        self.link.send(to, &self.packet)
    }

    fn enter(&mut self, now: f64, code: RoomCode, public: SocketAddr, local: Option<SocketAddr>) -> bool {
        let id = self.draw() as u32;
        let Some(room) = self.rooms.get_mut(&code) else {
            return false;
        };
        let taken = |seat: &u8| room.members.iter().any(|member| member.place.seat == *seat);
        let Some(seat) = (0..room.seats).find(|seat| !taken(seat)) else {
            return false;
        };
        room.members.push(Member {
            place: Place {
                seat,
                id,
                public,
                local,
            },
            heard: now,
            allowance: 0.0,
            refilled: now,
        });
        self.inside.insert(public, code);
        true
    }

    fn open(&mut self, now: f64, from: SocketAddr, mut packet: Reader<'_>) -> Result<()> {
        let protocol = packet.u32()?;
        let (seats, flags) = (packet.byte()?, packet.byte()?);
        let local = read_address(&mut packet)?;
        let info = read_info(&mut packet)?;
        if self.inside.contains_key(&from) {
            return self.keep(now, from);
        }
        let home = network(from.ip());
        let openers = self.rooms.values().filter_map(|room| room.members.first());
        let own = openers.filter(|opener| network(opener.place.public.ip()) == home);
        let full = self.rooms.len() >= self.desc.rooms || own.count() >= self.desc.rooms_per_address;
        if full || !(2..=MOST_MEMBERS as u8).contains(&seats) {
            return self.refuse(from, self.mark(from));
        }
        let code = loop {
            let code = RoomCode::new(self.draw());
            if !self.rooms.contains_key(&code) {
                break code;
            }
        };
        let room = Room {
            protocol,
            token: self.draw(),
            seats,
            listed: flags & 1 != 0,
            mesh: flags & 2 != 0,
            info: info.to_vec(),
            members: Vec::with_capacity(usize::from(seats)),
        };
        self.rooms.insert(code, room);
        self.enter(now, code, from, local);
        self.tell(code, None)
    }

    fn join(&mut self, now: f64, from: SocketAddr, mut packet: Reader<'_>) -> Result<()> {
        let protocol = packet.u32()?;
        let code = RoomCode::new(packet.u32()?.into());
        let local = read_address(&mut packet)?;
        if self.inside.get(&from) == Some(&code) {
            return self.keep(now, from);
        }
        self.leave(from)?;
        let fits = self
            .rooms
            .get(&code)
            .is_some_and(|room| room.protocol == protocol);
        if !fits || !self.enter(now, code, from, local) {
            return self.refuse(from, self.mark(from));
        }
        self.tell(code, None)
    }

    fn keep(&mut self, now: f64, from: SocketAddr) -> Result<()> {
        let Some(code) = self.inside.get(&from).copied() else {
            return self.refuse(from, self.mark(from));
        };
        if let Some(room) = self.rooms.get_mut(&code) {
            let mut members = room.members.iter_mut();
            if let Some(member) = members.find(|member| member.place.public == from) {
                member.heard = now;
            }
        }
        self.tell(code, Some(from))
    }

    fn leave(&mut self, from: SocketAddr) -> Result<()> {
        let Some(code) = self.inside.remove(&from) else {
            return Ok(());
        };
        let Some(room) = self.rooms.get_mut(&code) else {
            return Ok(());
        };
        if room
            .members
            .first()
            .is_some_and(|opener| opener.place.public == from)
        {
            let room = self.rooms.remove(&code);
            for member in room.iter().flat_map(|room| &room.members) {
                self.inside.remove(&member.place.public);
                let address = member.place.public;
                if address != from {
                    self.refuse(address, self.mark(address))?;
                }
            }
            return Ok(());
        }
        room.members.retain(|member| member.place.public != from);
        self.tell(code, None)
    }

    fn tell(&mut self, code: RoomCode, only: Option<SocketAddr>) -> Result<()> {
        let Some(room) = self.rooms.get(&code) else {
            return Ok(());
        };
        let packet = &mut self.packet;
        for (rank, member) in room.members.iter().enumerate() {
            if only.is_some_and(|only| only != member.place.public) {
                continue;
            }
            packet.clear();
            packet.push(say::ROOM);
            packet.extend(self.secret.hash_one((member.place.public, "mark")).to_le_bytes());
            packet.extend(code.bits().to_le_bytes());
            packet.extend(room.token.to_le_bytes());
            packet.push(room.seats);
            packet.push(u8::from(self.desc.relayed_bytes_a_second > 0));
            packet.push(member.place.seat);
            packet.extend(member.place.id.to_le_bytes());
            put_address(packet, Some(member.place.public));
            put_info(packet, &room.info);
            for (other, place) in room.members.iter().map(|member| member.place).enumerate() {
                if other != rank && (room.mesh || rank == 0 || other == 0) {
                    packet.push(1);
                    packet.push(place.seat);
                    packet.extend(place.id.to_le_bytes());
                    put_address(packet, Some(place.public));
                    put_address(packet, place.local);
                }
            }
            packet.push(0);
            self.link.send(member.place.public, packet)?;
        }
        Ok(())
    }

    fn list(&mut self, from: SocketAddr, mut packet: Reader<'_>) -> Result<()> {
        let (protocol, skipped) = (packet.u32()?, packet.u16()?);
        let packet = &mut self.packet;
        packet.clear();
        packet.push(say::ROOMS);
        packet.extend(self.secret.hash_one((from, "mark")).to_le_bytes());
        packet.extend(skipped.to_le_bytes());
        let fitting = self.rooms.iter().filter(|(_, room)| {
            room.listed && room.protocol == protocol && room.members.len() < usize::from(room.seats)
        });
        for (code, room) in fitting.skip(usize::from(skipped)) {
            if packet.len() + room.info.len() + 10 > PACKET_BYTES {
                break;
            }
            packet.push(1);
            packet.extend(code.bits().to_le_bytes());
            packet.push(room.members.len() as u8);
            packet.push(room.seats);
            put_info(packet, &room.info);
        }
        packet.push(0);
        self.link.send(from, packet)
    }

    fn relay(&mut self, now: f64, from: SocketAddr, bytes: &[u8]) -> Result<()> {
        let mut head = Reader::new(bytes);
        let (_, to) = (head.byte()?, head.u32()?);
        let room = self.inside.get(&from).and_then(|code| self.rooms.get_mut(code));
        let Some(room) = room else {
            return Ok(());
        };
        let target = room.members.iter().find(|member| member.place.id == to);
        let target = target.map(|member| member.place.public);
        let mut members = room.members.iter_mut();
        let sender = members.find(|member| member.place.public == from);
        let (Some(target), Some(sender)) = (target, sender) else {
            return Ok(());
        };
        let rate = f64::from(self.desc.relayed_bytes_a_second);
        let gained = (now - sender.refilled) * rate;
        sender.allowance = (sender.allowance + gained).min(rate * BURST);
        sender.refilled = now;
        if sender.allowance < bytes.len() as f64 {
            return Ok(());
        }
        sender.allowance -= bytes.len() as f64;
        self.relayed += bytes.len() as u64;
        self.packet.clear();
        self.packet.push(say::RELAY);
        self.packet.extend(sender.place.id.to_le_bytes());
        self.packet.extend_from_slice(&bytes[RELAY_HEAD..]);
        self.link.send(target, &self.packet)
    }
}
